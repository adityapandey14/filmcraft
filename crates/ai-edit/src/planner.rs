//! Making a plan with the chosen provider, falling back to the built-in planner when the provider
//! can't be reached or answers with something unusable. The calls themselves are passed in, so
//! this runs the same in tests, in the engine and in the browser build (which has no providers).

use serde_json::Value;

use crate::context::VideoContext;
use crate::plan::EditPlan;
use crate::prompt::{Budget, parse_plan, system_prompt, user_prompt};
use crate::providers::{HttpRequest, Image, ProviderConfig, ProviderInfo, ProviderKind, build_request, parse_response};
use crate::styles::StyleParams;
use crate::{AiError, Result};

/// What to plan.
pub struct PlanRequest<'a> {
    pub ctx: &'a VideoContext,
    pub style: &'a StyleParams,
    /// The mix as the user sees it (`Reels / TikTok 60% + Trip / travel film 40%`).
    pub style_name: &'a str,
    /// The user's own instructions for this edit.
    pub notes: Option<&'a str>,
    /// Text for the opening hook.
    pub title: Option<&'a str>,
    pub variation: u64,
    pub provider: &'a ProviderInfo,
    pub config: &'a ProviderConfig,
    /// Stills of the strongest shots, for providers that can see.
    pub images: &'a [Image],
}

/// The plan and how it was made.
#[derive(Clone, Debug)]
pub struct PlanOutcome {
    pub plan: EditPlan,
    /// Who planned it (`Anthropic Claude (claude-sonnet-5-5)`, `Built-in (no AI model)`).
    pub planned_by: String,
    /// Why the built-in plan was used instead of the provider's, when it was.
    pub fallback: Option<String>,
    /// What was repaired in the provider's plan.
    pub repairs: Vec<String>,
}

/// The transports: an HTTP call (status and JSON body) and the Apple helper (system, user → text).
pub struct Transports<'a> {
    pub http: &'a mut dyn FnMut(&HttpRequest) -> Result<(u16, Value)>,
    pub apple: &'a mut dyn FnMut(&str, &str) -> Result<String>,
}

/// Plan with the requested provider; never fails: a provider error gives the built-in plan with
/// the reason in [`PlanOutcome::fallback`].
pub fn make_plan(req: &PlanRequest, t: &mut Transports) -> PlanOutcome {
    let draft = crate::heuristic::plan(req.ctx, req.style, req.variation, req.title);
    if req.provider.kind == ProviderKind::Builtin {
        return PlanOutcome { plan: draft, planned_by: req.provider.name.to_string(), fallback: None, repairs: Vec::new() };
    }
    let model = if req.config.model.trim().is_empty() { req.provider.default_model.to_string() } else { req.config.model.trim().to_string() };
    let planned_by = if model.is_empty() || model == "system" { req.provider.name.to_string() } else { format!("{} ({model})", req.provider.name) };
    match ask(req, t, &draft) {
        Ok((plan, repairs)) => PlanOutcome { plan, planned_by, fallback: None, repairs },
        Err(e) => PlanOutcome { plan: draft, planned_by: "Built-in (no AI model)".into(), fallback: Some(format!("{planned_by}: {e}")), repairs: Vec::new() },
    }
}

fn ask(req: &PlanRequest, t: &mut Transports, draft: &EditPlan) -> Result<(EditPlan, Vec<String>)> {
    let budget = if req.provider.kind == ProviderKind::Apple { Budget::Compact } else { Budget::Full };
    let system = system_prompt();
    let user = user_prompt(req.ctx, req.style, req.style_name, req.notes, Some(draft), budget);
    let answer = match req.provider.kind {
        ProviderKind::Apple => (t.apple)(&system, &user)?,
        _ => {
            let http = build_request(req.provider, req.config, &system, &user, req.images)?;
            let (status, body) = (t.http)(&http)?;
            parse_response(req.provider.kind, status, &body)?
        }
    };
    let mut plan = parse_plan(&answer, req.style).map_err(AiError::BadAnswer)?;
    // the frame shape is the user's choice (the style), not the model's
    plan.aspect = req.style.aspect;
    if plan.title.is_none() {
        plan.title = req.title.map(str::to_string);
    }
    let repairs = plan.validate(req.ctx, req.style).map_err(AiError::BadAnswer)?;
    Ok((plan, repairs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::{ClipContext, Shot};
    use crate::providers::find;
    use crate::styles::find as style;

    fn ctx() -> VideoContext {
        let shots = (0..4)
            .map(|k| Shot {
                id: format!("c1s{}", k + 1),
                clip: 0,
                start: k as f64 * 3.0,
                end: k as f64 * 3.0 + 3.0,
                motion: 0.5,
                brightness: 0.5,
                ..Default::default()
            })
            .collect();
        VideoContext {
            clips: vec![ClipContext { id: "c1".into(), name: "a".into(), seconds: 12.0, width: 1920, height: 1080, fps: 30.0, shots, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn a_good_answer_is_used_and_a_failing_provider_falls_back_to_the_built_in_plan() {
        let ctx = ctx();
        let st = style("reels").map(|p| p.params).unwrap_or_else(|| panic!("reels"));
        let info = find("claude").unwrap_or_else(|| panic!("claude"));
        let cfg = ProviderConfig { api_key: Some("k".into()), ..Default::default() };
        let req =
            PlanRequest { ctx: &ctx, style: &st, style_name: "Reels", notes: None, title: None, variation: 0, provider: &info, config: &cfg, images: &[] };
        let body = serde_json::json!({"content":[{"type":"text","text":"{\"segments\":[{\"shot\":\"c1s3\",\"in\":6.5,\"out\":7.5}],\"stickers\":[{\"segment\":0,\"sticker\":\"wow\"}]}"}]});
        let mut http = |_: &HttpRequest| Ok((200u16, body.clone()));
        let mut apple = |_: &str, _: &str| Err(AiError::NotConfigured("no".into()));
        let out = make_plan(&req, &mut Transports { http: &mut http, apple: &mut apple });
        assert!(out.fallback.is_none(), "{:?}", out.fallback);
        assert_eq!(out.plan.segments.len(), 1);
        assert_eq!(out.plan.stickers.len(), 1);

        let mut down = |_: &HttpRequest| Err(AiError::Request("offline".into()));
        let out = make_plan(&req, &mut Transports { http: &mut down, apple: &mut apple });
        assert!(out.fallback.as_deref().is_some_and(|f| f.contains("offline")));
        assert!(!out.plan.segments.is_empty(), "the built-in plan is used");
    }
}
