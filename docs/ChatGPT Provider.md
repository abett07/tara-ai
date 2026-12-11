# ChatGPT provider — official subscription authorization

Decision (2026-12-11): Add the official Sign in with ChatGPT (SIWC) flow for eligible local/open-source clients. Use the existing provider settings, not a separate interface. Identity sign-in and plan-sharing consent are independent; an authenticated identity alone cannot authorize inference. Account eligibility and shared allowance are determined by OpenAI. Commercial/remote hosting may require partner approval; ordinary API-key billing remains separate.

Official references (reviewed 2026-12-11):
- https://developers.openai.com/siwc/quickstart
- https://developers.openai.com/siwc/token-sharing-open-source
- https://developers.openai.com/siwc/token-sharing-open-source/sign-in
- https://developers.openai.com/siwc/token-sharing-open-source/profiles-and-sessions
- https://developers.openai.com/siwc/token-sharing-open-source/models-and-inference
- https://developers.openai.com/siwc/token-sharing-open-source/preview-limitations
- https://help.openai.com/en/articles/20001542-using-your-chatgpt-plan-in-other-apps-and-sites

## Acceptance gates
- AUTH-01: Explicit system-browser sign-in. Register with the documented dynamic-client flow, stable opaque host identifier, fresh random state/nonce, PKCE S256, and exact loopback URI. Reuse issued client ID on reauthorization.
- AUTH-02: Validate callback state and issued client ID; handle denial without exchanging code. Code exchange over official TLS endpoint. Verify ID-token signature/JWKS, issuer, audience, expiry and nonce; bind registration to verified subject. Validate returned plan scopes.
- AUTH-03: Separate protected credential records per account/client registration; atomic owner-only writes or supported OS credential storage; serialized token refresh, revocation, expiry, offline and denied-consent handling. No tokens in DB, Git, Obsidian, logs, URLs (except documented ID-token hint), or agent context. Never reuse or scrape Codex/ChatGPT login files.
- AUTH-04: List eligible models through official /v1/models; choose from account-specific available slugs. Use OAuth access token only with official /v1/responses, stream=true, store=false, and supported inputs. Never route OAuth token to a custom endpoint; never fall back to paid API silently. Retain separate API-key and local provider modes.
- AUTH-05: Process completed, failed, incomplete, cancelled and disconnected streams accurately; local conversation history and context selection remain Stillroom-owned. Existing chat, bots and authorized workflows share provider selection, not blanket tool authorization.
- AUTH-06: Existing Settings: sign-in, plan consent, selected account/model, usage/limits link, switch/sign-out. No new top-level navigation. Test denied consent, state mismatch, wrong account, expired/revoked credentials, model availability, quota, token redaction, restart and isolation before live release.
- AUTH-07: Honor supported endpoint limitations. Hosted native computer use, file search, image generation and hosted connectors are not automatically available with this route. Use separate explicitly authorized local capability adapters only when needed.

Current status: design and isolated callback/scope/request-contract tests only. Live browser OAuth, cryptography, credential storage, token exchange, model discovery, SSE transport, settings and real inference are not connected. No account authorization or network request performed. User must consent in the official browser flow once implemented.
