//! I2 OmniRoute Free Auto / Groq free-tier admission and zero-cost receipt
//! verification. Everything here is offline and fail-closed: no account, key,
//! network call, catalog fetch, or paid fallback exists in this module.
//!
//! The reviewed free catalog is supplied by the caller; an empty catalog
//! (the only state justified until a live free catalog is verified against a
//! real Free-plan account) denies every request. A receipt proves zero cost
//! only when it is bound to that exact catalog digest, names an allowlisted
//! free model, carries `cost_microunits == 0` on the `free` plan, has
//! consistent token arithmetic, is fresh, and its SHA-256 seal matches.
//! Mock fixtures are labeled [`ProofSource::MockFixtureNotLive`] and are
//! rejected by the live verifier, so local tests can never be presented as
//! live provider evidence.

use ring::digest::{Context, SHA256};
use serde_json::{Map, Value};

pub(crate) const MAX_RECEIPT_AGE_SECS: u64 = 7 * 24 * 60 * 60;
pub(crate) const MAX_CLOCK_SKEW_SECS: u64 = 300;
const MAX_TOKENS_PER_RECEIPT: u64 = 10_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CatalogEntry {
    pub provider: String,
    pub model: String,
    pub free: bool,
    pub cost_microunits_per_1k_tokens: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GuardError {
    DuplicateEntry,
    InvalidEntry,
    InvalidQuota,
}

fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value == value.trim()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | ':'))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest_fields(domain: &str, fields: &[String]) -> String {
    let mut ctx = Context::new(&SHA256);
    ctx.update(domain.as_bytes());
    for field in fields {
        ctx.update(&(field.len() as u64).to_be_bytes());
        ctx.update(field.as_bytes());
    }
    hex(ctx.finish().as_ref())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FreeCatalog {
    entries: Vec<CatalogEntry>,
    digest: String,
}

impl FreeCatalog {
    pub(crate) fn new(mut entries: Vec<CatalogEntry>) -> Result<Self, GuardError> {
        for entry in &entries {
            if !valid_name(&entry.provider)
                || !valid_name(&entry.model)
                || (entry.free && entry.cost_microunits_per_1k_tokens != 0)
                || (!entry.free && entry.cost_microunits_per_1k_tokens == 0)
            {
                return Err(GuardError::InvalidEntry);
            }
        }
        entries.sort_by(|a, b| (&a.provider, &a.model).cmp(&(&b.provider, &b.model)));
        if entries
            .windows(2)
            .any(|w| w[0].provider == w[1].provider && w[0].model == w[1].model)
        {
            return Err(GuardError::DuplicateEntry);
        }
        let fields: Vec<String> = entries
            .iter()
            .flat_map(|e| {
                [
                    e.provider.clone(),
                    e.model.clone(),
                    e.free.to_string(),
                    e.cost_microunits_per_1k_tokens.to_string(),
                ]
            })
            .collect();
        let digest = digest_fields("tara.i2.free-catalog.v1", &fields);
        Ok(Self { entries, digest })
    }

    /// The fail-closed default until a live free catalog is verified.
    pub(crate) fn empty() -> Self {
        Self::new(Vec::new()).expect("empty catalog is valid")
    }

    pub(crate) fn digest(&self) -> &str {
        &self.digest
    }

    pub(crate) fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    fn lookup(&self, provider: &str, model: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|e| e.provider == provider && e.model == model)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Quota {
    pub max_requests: u32,
    pub max_tokens: u64,
    pub window_secs: u64,
}

/// There is deliberately no paid variant: denial is terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fallback {
    None,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Permit {
    pub provider: String,
    pub model: String,
    pub catalog_digest: String,
    pub reserved_tokens: u64,
    pub fallback: Fallback,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Deny {
    MissingKey,
    UnknownModel,
    PaidModel,
    InvalidEstimate,
    QuotaRequests,
    QuotaTokens,
    ClockRegression,
}

pub(crate) struct FreeTierGuard {
    catalog: FreeCatalog,
    quota: Quota,
    window_start: Option<u64>,
    requests_used: u32,
    tokens_used: u64,
}

impl FreeTierGuard {
    pub(crate) fn new(catalog: FreeCatalog, quota: Quota) -> Result<Self, GuardError> {
        if quota.max_requests == 0 || quota.max_tokens == 0 || quota.window_secs == 0 {
            return Err(GuardError::InvalidQuota);
        }
        Ok(Self {
            catalog,
            quota,
            window_start: None,
            requests_used: 0,
            tokens_used: 0,
        })
    }

    /// Admit one request against the free allowlist and window quota.
    /// `key_present` is custody metadata only; the key itself never enters
    /// this module. Every denial is terminal — no paid fallback is offered.
    pub(crate) fn admit(
        &mut self,
        provider: &str,
        model: &str,
        estimated_tokens: u64,
        key_present: bool,
        now_unix: u64,
    ) -> Result<Permit, Deny> {
        if !key_present {
            return Err(Deny::MissingKey);
        }
        let entry = self
            .catalog
            .lookup(provider, model)
            .ok_or(Deny::UnknownModel)?;
        if !entry.free || entry.cost_microunits_per_1k_tokens != 0 {
            return Err(Deny::PaidModel);
        }
        if estimated_tokens == 0 || estimated_tokens > MAX_TOKENS_PER_RECEIPT {
            return Err(Deny::InvalidEstimate);
        }
        match self.window_start {
            None => self.window_start = Some(now_unix),
            Some(start) if now_unix < start => return Err(Deny::ClockRegression),
            Some(start) if now_unix - start >= self.quota.window_secs => {
                self.window_start = Some(now_unix);
                self.requests_used = 0;
                self.tokens_used = 0;
            }
            Some(_) => {}
        }
        if self.requests_used >= self.quota.max_requests {
            return Err(Deny::QuotaRequests);
        }
        if estimated_tokens > self.quota.max_tokens - self.tokens_used.min(self.quota.max_tokens) {
            return Err(Deny::QuotaTokens);
        }
        self.requests_used += 1;
        self.tokens_used += estimated_tokens;
        Ok(Permit {
            provider: provider.to_string(),
            model: model.to_string(),
            catalog_digest: self.catalog.digest.clone(),
            reserved_tokens: estimated_tokens,
            fallback: Fallback::None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProofSource {
    LiveProvider,
    MockFixtureNotLive,
}

impl ProofSource {
    fn as_str(self) -> &'static str {
        match self {
            Self::LiveProvider => "live_provider",
            Self::MockFixtureNotLive => "mock_fixture_not_live",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        match value {
            "live_provider" => Some(Self::LiveProvider),
            "mock_fixture_not_live" => Some(Self::MockFixtureNotLive),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Receipt {
    pub schema_version: u32,
    pub source: ProofSource,
    pub provider: String,
    pub model: String,
    pub request_id: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
    pub cost_microunits: u64,
    pub currency: String,
    pub billing_plan: String,
    pub catalog_digest: String,
    pub issued_at_unix: u64,
    pub receipt_digest: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReceiptError {
    Malformed,
    UnsupportedSchema,
    MockNotLiveProof,
    DigestMismatch,
    CatalogDigestMismatch,
    UnknownModel,
    PaidModel,
    NonzeroCost,
    NotFreePlan,
    TokenTotalMismatch,
    StaleReceipt,
    FutureReceipt,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct VerifiedReceipt {
    pub provider: String,
    pub model: String,
    pub request_id: String,
    pub total_tokens: u64,
    pub cost_microunits: u64,
    /// True only for a live-provider receipt accepted by the live verifier.
    pub live_proof: bool,
}

fn receipt_fields(receipt: &Receipt) -> Vec<String> {
    vec![
        receipt.schema_version.to_string(),
        receipt.source.as_str().to_string(),
        receipt.provider.clone(),
        receipt.model.clone(),
        receipt.request_id.clone(),
        receipt.prompt_tokens.to_string(),
        receipt.completion_tokens.to_string(),
        receipt.total_tokens.to_string(),
        receipt.cost_microunits.to_string(),
        receipt.currency.clone(),
        receipt.billing_plan.clone(),
        receipt.catalog_digest.clone(),
        receipt.issued_at_unix.to_string(),
    ]
}

/// Seal a receipt with its canonical digest. In production the seal must be
/// produced from provider-issued fields at ingest; here it also builds the
/// clearly-labeled mock fixtures used by tests.
pub(crate) fn seal_receipt(mut receipt: Receipt) -> Receipt {
    receipt.receipt_digest =
        digest_fields("tara.i2.zero-cost-receipt.v1", &receipt_fields(&receipt));
    receipt
}

fn verify(
    receipt: &Receipt,
    catalog: &FreeCatalog,
    now_unix: u64,
    require_live: bool,
) -> Result<VerifiedReceipt, ReceiptError> {
    if receipt.schema_version != 1 {
        return Err(ReceiptError::UnsupportedSchema);
    }
    if require_live && receipt.source != ProofSource::LiveProvider {
        return Err(ReceiptError::MockNotLiveProof);
    }
    if !valid_name(&receipt.provider)
        || !valid_name(&receipt.model)
        || !valid_name(&receipt.request_id)
        || receipt.currency != "USD"
    {
        return Err(ReceiptError::Malformed);
    }
    let expected = digest_fields("tara.i2.zero-cost-receipt.v1", &receipt_fields(receipt));
    if receipt.receipt_digest != expected {
        return Err(ReceiptError::DigestMismatch);
    }
    if receipt.catalog_digest != catalog.digest {
        return Err(ReceiptError::CatalogDigestMismatch);
    }
    let entry = catalog
        .lookup(&receipt.provider, &receipt.model)
        .ok_or(ReceiptError::UnknownModel)?;
    if !entry.free || entry.cost_microunits_per_1k_tokens != 0 {
        return Err(ReceiptError::PaidModel);
    }
    if receipt.billing_plan != "free" {
        return Err(ReceiptError::NotFreePlan);
    }
    if receipt.cost_microunits != 0 {
        return Err(ReceiptError::NonzeroCost);
    }
    if receipt.prompt_tokens == 0
        || receipt.total_tokens > MAX_TOKENS_PER_RECEIPT
        || receipt.prompt_tokens.checked_add(receipt.completion_tokens)
            != Some(receipt.total_tokens)
    {
        return Err(ReceiptError::TokenTotalMismatch);
    }
    if receipt.issued_at_unix > now_unix.saturating_add(MAX_CLOCK_SKEW_SECS) {
        return Err(ReceiptError::FutureReceipt);
    }
    if now_unix.saturating_sub(receipt.issued_at_unix) > MAX_RECEIPT_AGE_SECS {
        return Err(ReceiptError::StaleReceipt);
    }
    Ok(VerifiedReceipt {
        provider: receipt.provider.clone(),
        model: receipt.model.clone(),
        request_id: receipt.request_id.clone(),
        total_tokens: receipt.total_tokens,
        cost_microunits: receipt.cost_microunits,
        live_proof: receipt.source == ProofSource::LiveProvider,
    })
}

/// Structural verification; a mock fixture may pass but is flagged
/// `live_proof == false`.
pub(crate) fn verify_zero_cost_receipt(
    receipt: &Receipt,
    catalog: &FreeCatalog,
    now_unix: u64,
) -> Result<VerifiedReceipt, ReceiptError> {
    verify(receipt, catalog, now_unix, false)
}

/// The only verifier whose success may be cited as live zero-cost proof.
pub(crate) fn verify_live_zero_cost_receipt(
    receipt: &Receipt,
    catalog: &FreeCatalog,
    now_unix: u64,
) -> Result<VerifiedReceipt, ReceiptError> {
    verify(receipt, catalog, now_unix, true)
}

const RECEIPT_KEYS: [&str; 14] = [
    "schema_version",
    "source",
    "provider",
    "model",
    "request_id",
    "prompt_tokens",
    "completion_tokens",
    "total_tokens",
    "cost_microunits",
    "currency",
    "billing_plan",
    "catalog_digest",
    "issued_at_unix",
    "receipt_digest",
];

fn json_u64(map: &Map<String, Value>, key: &str) -> Result<u64, ReceiptError> {
    // as_u64 rejects floats (including 0.0), negatives, and strings.
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or(ReceiptError::Malformed)
}

fn json_str<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a str, ReceiptError> {
    map.get(key)
        .and_then(Value::as_str)
        .ok_or(ReceiptError::Malformed)
}

/// Strict receipt JSON: exact key set, integer-only numeric fields.
pub(crate) fn parse_receipt_json(json: &str) -> Result<Receipt, ReceiptError> {
    let value: Value = serde_json::from_str(json).map_err(|_| ReceiptError::Malformed)?;
    let map = value.as_object().ok_or(ReceiptError::Malformed)?;
    if map.len() != RECEIPT_KEYS.len() || !RECEIPT_KEYS.iter().all(|k| map.contains_key(*k)) {
        return Err(ReceiptError::Malformed);
    }
    Ok(Receipt {
        schema_version: u32::try_from(json_u64(map, "schema_version")?)
            .map_err(|_| ReceiptError::Malformed)?,
        source: ProofSource::parse(json_str(map, "source")?).ok_or(ReceiptError::Malformed)?,
        provider: json_str(map, "provider")?.to_string(),
        model: json_str(map, "model")?.to_string(),
        request_id: json_str(map, "request_id")?.to_string(),
        prompt_tokens: json_u64(map, "prompt_tokens")?,
        completion_tokens: json_u64(map, "completion_tokens")?,
        total_tokens: json_u64(map, "total_tokens")?,
        cost_microunits: json_u64(map, "cost_microunits")?,
        currency: json_str(map, "currency")?.to_string(),
        billing_plan: json_str(map, "billing_plan")?.to_string(),
        catalog_digest: json_str(map, "catalog_digest")?.to_string(),
        issued_at_unix: json_u64(map, "issued_at_unix")?,
        receipt_digest: json_str(map, "receipt_digest")?.to_string(),
    })
}

pub(crate) fn receipt_to_json(receipt: &Receipt) -> String {
    serde_json::json!({
        "schema_version": receipt.schema_version,
        "source": receipt.source.as_str(),
        "provider": receipt.provider,
        "model": receipt.model,
        "request_id": receipt.request_id,
        "prompt_tokens": receipt.prompt_tokens,
        "completion_tokens": receipt.completion_tokens,
        "total_tokens": receipt.total_tokens,
        "cost_microunits": receipt.cost_microunits,
        "currency": receipt.currency,
        "billing_plan": receipt.billing_plan,
        "catalog_digest": receipt.catalog_digest,
        "issued_at_unix": receipt.issued_at_unix,
        "receipt_digest": receipt.receipt_digest,
    })
    .to_string()
}

/// Exact pinned Groq route for the I2 receipt harness
/// (`scripts/i2-groq-receipt-harness.py` asserts the same values).
pub(crate) const GROQ_BASE_URL: &str = "https://api.groq.com/openai/v1";

/// Routing configuration under assertion. `fallback_provider` exists only
/// so a configured fallback can be rejected: there is no paid fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RoutingConfig {
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub fallback_provider: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RoutingError {
    PaidFallbackConfigured,
    WrongProvider,
    WrongBaseUrl,
    AutoFreeModel,
    UnknownModel,
    PaidModel,
}

impl RoutingConfig {
    /// No-paid-fallback routing assertion, checked before any key use or
    /// network dispatch. Failure is terminal and fails closed.
    pub(crate) fn assert_no_paid_fallback(
        &self,
        catalog: &FreeCatalog,
    ) -> Result<(), RoutingError> {
        if self.fallback_provider.is_some() {
            return Err(RoutingError::PaidFallbackConfigured);
        }
        if self.provider != "groq" {
            return Err(RoutingError::WrongProvider);
        }
        if self.base_url.trim_end_matches('/') != GROQ_BASE_URL {
            // Rejects OmniRoute gateways (port 20128) and every other host.
            return Err(RoutingError::WrongBaseUrl);
        }
        if self.model.trim().eq_ignore_ascii_case("auto:free") {
            return Err(RoutingError::AutoFreeModel);
        }
        let entry = catalog
            .lookup(&self.provider, &self.model)
            .ok_or(RoutingError::UnknownModel)?;
        if !entry.free || entry.cost_microunits_per_1k_tokens != 0 {
            return Err(RoutingError::PaidModel);
        }
        Ok(())
    }
}

/// Terminal classification of one provider attempt. Every non-200 outcome
/// is terminal: no automatic retry (a 429 waits for an explicit operator
/// re-run after Retry-After) and no fallback of any kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProviderOutcome {
    Completed,
    RateLimited { retry_after_secs: Option<u64> },
    Terminal { status: u16 },
}

impl ProviderOutcome {
    pub(crate) fn fallback(&self) -> Fallback {
        Fallback::None
    }

    pub(crate) fn auto_retry(&self) -> bool {
        false
    }

    pub(crate) fn is_terminal(&self) -> bool {
        !matches!(self, Self::Completed)
    }
}

pub(crate) fn classify_provider_status(
    status: u16,
    retry_after_secs: Option<u64>,
) -> ProviderOutcome {
    match status {
        200 => ProviderOutcome::Completed,
        429 => ProviderOutcome::RateLimited { retry_after_secs },
        other => ProviderOutcome::Terminal { status: other },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // MOCK_NOT_LIVE fixtures only: no Groq/OmniRoute account, key, network
    // call, or provider-issued receipt exists behind any value in this module.
    const NOW: u64 = 1_800_000_000;

    fn mock_catalog() -> FreeCatalog {
        FreeCatalog::new(vec![
            CatalogEntry {
                provider: "groq".into(),
                model: "mock-free-model-a".into(),
                free: true,
                cost_microunits_per_1k_tokens: 0,
            },
            CatalogEntry {
                provider: "groq".into(),
                model: "mock-free-model-b".into(),
                free: true,
                cost_microunits_per_1k_tokens: 0,
            },
            CatalogEntry {
                provider: "groq".into(),
                model: "mock-paid-model".into(),
                free: false,
                cost_microunits_per_1k_tokens: 500,
            },
        ])
        .unwrap()
    }

    fn mock_receipt(catalog: &FreeCatalog) -> Receipt {
        seal_receipt(Receipt {
            schema_version: 1,
            source: ProofSource::MockFixtureNotLive,
            provider: "groq".into(),
            model: "mock-free-model-a".into(),
            request_id: "mock-req-0001".into(),
            prompt_tokens: 120,
            completion_tokens: 30,
            total_tokens: 150,
            cost_microunits: 0,
            currency: "USD".into(),
            billing_plan: "free".into(),
            catalog_digest: catalog.digest().to_string(),
            issued_at_unix: NOW - 60,
            receipt_digest: String::new(),
        })
    }

    fn guard() -> FreeTierGuard {
        FreeTierGuard::new(
            mock_catalog(),
            Quota {
                max_requests: 2,
                max_tokens: 1_000,
                window_secs: 60,
            },
        )
        .unwrap()
    }

    #[test]
    fn i2_mock_receipt_verifies_structurally_but_is_not_live_proof() {
        let catalog = mock_catalog();
        let verified = verify_zero_cost_receipt(&mock_receipt(&catalog), &catalog, NOW).unwrap();
        assert_eq!(verified.provider, "groq");
        assert_eq!(verified.model, "mock-free-model-a");
        assert_eq!(verified.total_tokens, 150);
        assert_eq!(verified.cost_microunits, 0);
        assert!(!verified.live_proof);
    }

    #[test]
    fn i2_live_verifier_rejects_mock_fixture() {
        let catalog = mock_catalog();
        assert_eq!(
            verify_live_zero_cost_receipt(&mock_receipt(&catalog), &catalog, NOW),
            Err(ReceiptError::MockNotLiveProof)
        );
    }

    #[test]
    fn i2_tampered_receipt_fields_break_digest() {
        let catalog = mock_catalog();
        let mut by_tokens = mock_receipt(&catalog);
        by_tokens.completion_tokens = 31;
        by_tokens.total_tokens = 151;
        assert_eq!(
            verify_zero_cost_receipt(&by_tokens, &catalog, NOW),
            Err(ReceiptError::DigestMismatch)
        );
        let mut by_model = mock_receipt(&catalog);
        by_model.model = "mock-free-model-b".into();
        assert_eq!(
            verify_zero_cost_receipt(&by_model, &catalog, NOW),
            Err(ReceiptError::DigestMismatch)
        );
        let mut by_cost = mock_receipt(&catalog);
        by_cost.cost_microunits = 1;
        assert_eq!(
            verify_zero_cost_receipt(&by_cost, &catalog, NOW),
            Err(ReceiptError::DigestMismatch)
        );
    }

    #[test]
    fn i2_resealed_nonzero_cost_is_rejected() {
        let catalog = mock_catalog();
        let mut receipt = mock_receipt(&catalog);
        receipt.cost_microunits = 1;
        let receipt = seal_receipt(receipt);
        assert_eq!(
            verify_zero_cost_receipt(&receipt, &catalog, NOW),
            Err(ReceiptError::NonzeroCost)
        );
    }

    #[test]
    fn i2_resealed_paid_or_unknown_model_is_rejected() {
        let catalog = mock_catalog();
        let mut paid = mock_receipt(&catalog);
        paid.model = "mock-paid-model".into();
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(paid), &catalog, NOW),
            Err(ReceiptError::PaidModel)
        );
        let mut unknown = mock_receipt(&catalog);
        unknown.model = "mock-unlisted-model".into();
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(unknown), &catalog, NOW),
            Err(ReceiptError::UnknownModel)
        );
        let mut wrong_provider = mock_receipt(&catalog);
        wrong_provider.provider = "other".into();
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(wrong_provider), &catalog, NOW),
            Err(ReceiptError::UnknownModel)
        );
    }

    #[test]
    fn i2_resealed_catalog_digest_mismatch_is_rejected() {
        let catalog = mock_catalog();
        let mut receipt = mock_receipt(&catalog);
        receipt.catalog_digest = "0".repeat(64);
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(receipt), &catalog, NOW),
            Err(ReceiptError::CatalogDigestMismatch)
        );
    }

    #[test]
    fn i2_resealed_token_and_plan_lies_are_rejected() {
        let catalog = mock_catalog();
        let mut tokens = mock_receipt(&catalog);
        tokens.total_tokens = 149;
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(tokens), &catalog, NOW),
            Err(ReceiptError::TokenTotalMismatch)
        );
        let mut plan = mock_receipt(&catalog);
        plan.billing_plan = "paid".into();
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(plan), &catalog, NOW),
            Err(ReceiptError::NotFreePlan)
        );
        let mut schema = mock_receipt(&catalog);
        schema.schema_version = 2;
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(schema), &catalog, NOW),
            Err(ReceiptError::UnsupportedSchema)
        );
    }

    #[test]
    fn i2_stale_and_future_receipts_are_rejected() {
        let catalog = mock_catalog();
        let mut stale = mock_receipt(&catalog);
        stale.issued_at_unix = NOW - MAX_RECEIPT_AGE_SECS - 1;
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(stale), &catalog, NOW),
            Err(ReceiptError::StaleReceipt)
        );
        let mut future = mock_receipt(&catalog);
        future.issued_at_unix = NOW + MAX_CLOCK_SKEW_SECS + 1;
        assert_eq!(
            verify_zero_cost_receipt(&seal_receipt(future), &catalog, NOW),
            Err(ReceiptError::FutureReceipt)
        );
    }

    #[test]
    fn i2_receipt_json_is_strict() {
        let catalog = mock_catalog();
        let receipt = mock_receipt(&catalog);
        let json = receipt_to_json(&receipt);
        let parsed = parse_receipt_json(&json).unwrap();
        assert_eq!(parsed, receipt);
        assert!(verify_zero_cost_receipt(&parsed, &catalog, NOW).is_ok());

        let unknown_field = json.replacen('{', "{\"surprise\":true,", 1);
        assert_eq!(
            parse_receipt_json(&unknown_field),
            Err(ReceiptError::Malformed)
        );
        let cost_string = json.replace("\"cost_microunits\":0", "\"cost_microunits\":\"0\"");
        assert_eq!(
            parse_receipt_json(&cost_string),
            Err(ReceiptError::Malformed)
        );
        let cost_float = json.replace("\"cost_microunits\":0", "\"cost_microunits\":0.0");
        assert_eq!(
            parse_receipt_json(&cost_float),
            Err(ReceiptError::Malformed)
        );
        let missing = json.replace("\"billing_plan\":\"free\",", "");
        assert_eq!(parse_receipt_json(&missing), Err(ReceiptError::Malformed));
        assert_eq!(parse_receipt_json("[]"), Err(ReceiptError::Malformed));
        assert_eq!(parse_receipt_json("not json"), Err(ReceiptError::Malformed));
    }

    #[test]
    fn i2_guard_admits_allowlisted_free_model_with_key_and_no_fallback() {
        let mut guard = guard();
        let permit = guard
            .admit("groq", "mock-free-model-a", 100, true, NOW)
            .unwrap();
        assert_eq!(permit.provider, "groq");
        assert_eq!(permit.model, "mock-free-model-a");
        assert_eq!(permit.reserved_tokens, 100);
        assert_eq!(permit.fallback, Fallback::None);
        assert_eq!(permit.catalog_digest.len(), 64);
    }

    #[test]
    fn i2_guard_fails_closed_when_key_absent() {
        let mut guard = guard();
        assert_eq!(
            guard.admit("groq", "mock-free-model-a", 100, false, NOW),
            Err(Deny::MissingKey)
        );
    }

    #[test]
    fn i2_guard_denies_unknown_and_paid_without_paid_fallback() {
        let mut guard = guard();
        assert_eq!(
            guard.admit("groq", "mock-unlisted-model", 100, true, NOW),
            Err(Deny::UnknownModel)
        );
        assert_eq!(
            guard.admit("groq", "mock-paid-model", 100, true, NOW),
            Err(Deny::PaidModel)
        );
        assert_eq!(
            guard.admit("other", "mock-free-model-a", 100, true, NOW),
            Err(Deny::UnknownModel)
        );
    }

    #[test]
    fn i2_guard_empty_catalog_denies_everything() {
        let mut guard = FreeTierGuard::new(
            FreeCatalog::empty(),
            Quota {
                max_requests: 10,
                max_tokens: 10_000,
                window_secs: 60,
            },
        )
        .unwrap();
        assert_eq!(
            guard.admit("groq", "mock-free-model-a", 100, true, NOW),
            Err(Deny::UnknownModel)
        );
    }

    #[test]
    fn i2_guard_request_quota_caps_then_window_rolls_over() {
        let mut guard = guard();
        assert!(
            guard
                .admit("groq", "mock-free-model-a", 10, true, NOW)
                .is_ok()
        );
        assert!(
            guard
                .admit("groq", "mock-free-model-a", 10, true, NOW + 1)
                .is_ok()
        );
        assert_eq!(
            guard.admit("groq", "mock-free-model-a", 10, true, NOW + 2),
            Err(Deny::QuotaRequests)
        );
        assert!(
            guard
                .admit("groq", "mock-free-model-a", 10, true, NOW + 60)
                .is_ok()
        );
    }

    #[test]
    fn i2_guard_token_quota_denial_does_not_consume_budget() {
        let mut guard = guard();
        assert!(
            guard
                .admit("groq", "mock-free-model-a", 900, true, NOW)
                .is_ok()
        );
        assert_eq!(
            guard.admit("groq", "mock-free-model-a", 101, true, NOW),
            Err(Deny::QuotaTokens)
        );
        assert!(
            guard
                .admit("groq", "mock-free-model-a", 100, true, NOW)
                .is_ok()
        );
    }

    #[test]
    fn i2_guard_rejects_zero_estimate_and_clock_regression() {
        let mut guard = guard();
        assert_eq!(
            guard.admit("groq", "mock-free-model-a", 0, true, NOW),
            Err(Deny::InvalidEstimate)
        );
        assert!(
            guard
                .admit("groq", "mock-free-model-a", 10, true, NOW)
                .is_ok()
        );
        assert_eq!(
            guard.admit("groq", "mock-free-model-a", 10, true, NOW - 1),
            Err(Deny::ClockRegression)
        );
    }

    #[test]
    fn i2_catalog_and_quota_construction_reject_unsafe_shapes() {
        let entry = CatalogEntry {
            provider: "groq".into(),
            model: "mock-free-model-a".into(),
            free: true,
            cost_microunits_per_1k_tokens: 0,
        };
        assert_eq!(
            FreeCatalog::new(vec![entry.clone(), entry]),
            Err(GuardError::DuplicateEntry)
        );
        assert_eq!(
            FreeCatalog::new(vec![CatalogEntry {
                provider: " ".into(),
                model: "m".into(),
                free: true,
                cost_microunits_per_1k_tokens: 0,
            }]),
            Err(GuardError::InvalidEntry)
        );
        // A "free" flag with a nonzero price is a contradiction: refuse it.
        assert_eq!(
            FreeCatalog::new(vec![CatalogEntry {
                provider: "groq".into(),
                model: "mock-free-model-a".into(),
                free: true,
                cost_microunits_per_1k_tokens: 1,
            }]),
            Err(GuardError::InvalidEntry)
        );
        for quota in [
            Quota {
                max_requests: 0,
                max_tokens: 10,
                window_secs: 60,
            },
            Quota {
                max_requests: 1,
                max_tokens: 0,
                window_secs: 60,
            },
            Quota {
                max_requests: 1,
                max_tokens: 10,
                window_secs: 0,
            },
        ] {
            assert_eq!(
                FreeTierGuard::new(mock_catalog(), quota).map(|_| ()),
                Err(GuardError::InvalidQuota)
            );
        }
    }

    #[test]
    fn i2_catalog_digest_is_order_independent_and_content_bound() {
        let a = mock_catalog();
        let mut entries = a.entries().to_vec();
        entries.reverse();
        let b = FreeCatalog::new(entries).unwrap();
        assert_eq!(a.digest(), b.digest());
        let mut changed = a.entries().to_vec();
        changed[0].model = "mock-free-model-c".into();
        assert_ne!(a.digest(), FreeCatalog::new(changed).unwrap().digest());
    }

    fn groq_route(model: &str) -> RoutingConfig {
        RoutingConfig {
            provider: "groq".into(),
            base_url: GROQ_BASE_URL.into(),
            model: model.into(),
            fallback_provider: None,
        }
    }

    #[test]
    fn i2_routing_assertion_accepts_exact_groq_free_route() {
        assert_eq!(
            groq_route("mock-free-model-a").assert_no_paid_fallback(&mock_catalog()),
            Ok(())
        );
    }

    #[test]
    fn i2_routing_assertion_rejects_paid_fallback_and_gateways() {
        let catalog = mock_catalog();
        let mut paid_fallback = groq_route("mock-free-model-a");
        paid_fallback.fallback_provider = Some("openai".into());
        assert_eq!(
            paid_fallback.assert_no_paid_fallback(&catalog),
            Err(RoutingError::PaidFallbackConfigured)
        );
        let mut wrong_provider = groq_route("mock-free-model-a");
        wrong_provider.provider = "openai".into();
        assert_eq!(
            wrong_provider.assert_no_paid_fallback(&catalog),
            Err(RoutingError::WrongProvider)
        );
        let mut gateway = groq_route("mock-free-model-a");
        gateway.base_url = "http://127.0.0.1:20128/v1".into();
        assert_eq!(
            gateway.assert_no_paid_fallback(&catalog),
            Err(RoutingError::WrongBaseUrl)
        );
        assert_eq!(
            groq_route("auto:free").assert_no_paid_fallback(&catalog),
            Err(RoutingError::AutoFreeModel)
        );
        assert_eq!(
            groq_route("mock-paid-model").assert_no_paid_fallback(&catalog),
            Err(RoutingError::PaidModel)
        );
        assert_eq!(
            groq_route("unknown-model").assert_no_paid_fallback(&catalog),
            Err(RoutingError::UnknownModel)
        );
        assert_eq!(
            groq_route("mock-free-model-a").assert_no_paid_fallback(&FreeCatalog::empty()),
            Err(RoutingError::UnknownModel)
        );
    }

    #[test]
    fn i2_429_is_terminal_no_retry_no_paid_fallback() {
        let outcome = classify_provider_status(429, Some(30));
        assert_eq!(
            outcome,
            ProviderOutcome::RateLimited {
                retry_after_secs: Some(30)
            }
        );
        assert!(outcome.is_terminal());
        assert!(!outcome.auto_retry());
        assert_eq!(outcome.fallback(), Fallback::None);
    }

    #[test]
    fn i2_non200_failures_are_terminal_without_fallback() {
        for status in [400, 401, 403, 500, 503] {
            let outcome = classify_provider_status(status, None);
            assert_eq!(outcome, ProviderOutcome::Terminal { status });
            assert!(outcome.is_terminal());
            assert!(!outcome.auto_retry());
            assert_eq!(outcome.fallback(), Fallback::None);
        }
        assert_eq!(
            classify_provider_status(200, None),
            ProviderOutcome::Completed
        );
    }

    #[test]
    fn i2_catalog_digest_matches_harness_vector() {
        // Shared cross-language vector with
        // scripts/test_i2_groq_receipt_harness.py (same mock catalog).
        assert_eq!(
            mock_catalog().digest(),
            "221b0d2159146e758da3329c932557583ba12742abee4f1aa0f7ce07f0073e04"
        );
    }
}
