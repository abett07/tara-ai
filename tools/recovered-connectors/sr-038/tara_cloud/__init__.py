"""tara_cloud - T.A.R.A. SR-038 "cloud" (ASSUMED scope): privacy-first, client-side encrypted sync/backup across the
user's own devices over Tailscale, pluggable self-hosted backends, deployment packaging helpers. Stdlib core."""
from .backends import (Backend, LocalDirBackend, MemoryBackend, ObjectInfo, PUBLIC_CLOUD_STUBS, StubBackend,
                       make_backend)
from .config import CloudConfig
from .crypto import AesGcmCipher, Cipher, KeyMaterial, Sealer, load_key, read_secret
from .drafts import ApprovalGate, DraftStore
from .engine import SyncEngine
from .errors import *      # noqa: F401,F403
from .health import HealthState, handle_request, health_config
from .http import HttpClient
from .registry import build_tool_registry, call_tool
from .s3 import S3Backend
from .state import StateStore
from .tools import CloudTools
from .webdav import WebDavBackend

__version__ = "0.1.0"
