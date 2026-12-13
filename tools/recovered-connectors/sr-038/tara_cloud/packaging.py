"""Deployment helpers: render a hardened systemd unit, a Dockerfile and a docker-compose file (MinIO on the Pi bound to
the tailnet IP + the health endpoint) as TEXT. Nothing is written, started or deployed here; every value is validated
so it cannot inject extra directives. Secrets are never inlined: units/compose reference env files."""
import ipaddress
import re

_NAME = re.compile(r"^[a-z][a-z0-9_-]{0,31}$")
_PATH = re.compile(r"^/[A-Za-z0-9_./\-]{0,200}$")
_IMAGE = re.compile(r"^[a-z0-9][a-z0-9_./:@\-]{0,127}$")


def _name(v, what):
    if not isinstance(v, str) or not _NAME.match(v):
        raise ValueError("invalid %s" % what)
    return v


def _path(v, what):
    if not isinstance(v, str) or not _PATH.match(v) or ".." in v.split("/") or v == "/":
        raise ValueError("invalid %s (absolute path of safe characters required)" % what)
    return v


def _image(v):
    if not isinstance(v, str) or not _IMAGE.match(v):
        raise ValueError("invalid image name")
    return v


def _port(v):
    if isinstance(v, bool) or not isinstance(v, int) or not 1 <= v <= 65535:
        raise ValueError("invalid port")
    return v


def _tailnet_ip(v):
    try:
        ip = ipaddress.ip_address(v)
    except ValueError:
        raise ValueError("invalid IP address") from None
    if not (ip.is_loopback or ip in ipaddress.ip_network("100.64.0.0/10")):
        raise ValueError("bind to loopback or a Tailscale (100.64.0.0/10) address only")
    return str(ip)


def systemd_service(user="tara", workdir="/opt/tara-cloud", state_dir="/var/lib/tara-cloud",
                    env_file="/etc/tara-cloud/tara-cloud.env", bind="127.0.0.1", port=8787, python="/usr/bin/python3"):
    user, workdir, state_dir = _name(user, "user"), _path(workdir, "workdir"), _path(state_dir, "state_dir")
    env_file, python, bind, port = _path(env_file, "env_file"), _path(python, "python"), _tailnet_ip(bind), _port(port)
    return """[Unit]
Description=T.A.R.A. cloud sync health endpoint (self-hosted, client-side encrypted)
After=network-online.target tailscaled.service
Wants=network-online.target

[Service]
Type=simple
User=%(user)s
WorkingDirectory=%(workdir)s
# chmod 600 env file: TARA_CLOUD_KEY_FILE=..., TARA_CLOUD_ENABLED=1 ... (never put the key itself in this unit)
EnvironmentFile=%(env)s
ExecStart=%(py)s -m tara_cloud.healthd --bind %(bind)s --port %(port)d --status-file %(state)s/health.json
Restart=on-failure
RestartSec=10
UMask=0077
NoNewPrivileges=true
PrivateTmp=true
PrivateDevices=true
ProtectSystem=strict
ProtectHome=true
ReadWritePaths=%(state)s
ProtectKernelTunables=true
ProtectKernelModules=true
ProtectControlGroups=true
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
RestrictNamespaces=true
LockPersonality=true
CapabilityBoundingSet=
SystemCallArchitectures=native

[Install]
WantedBy=multi-user.target
""" % {"user": user, "workdir": workdir, "env": env_file, "py": python, "bind": bind, "port": port, "state": state_dir}


def dockerfile(base_image="python:3.12-slim", uid=10001, port=8787, install_cryptography=True):
    base_image, port = _image(base_image), _port(port)
    if not isinstance(uid, int) or isinstance(uid, bool) or not 1000 <= uid <= 65000:
        raise ValueError("invalid uid")
    pip = 'RUN pip install --no-cache-dir "cryptography>=42"\n' if install_cryptography else \
        "# cryptography NOT installed: AES-GCM sync is unavailable in this image\n"
    return """# Pin the base image by digest for reproducible builds.
FROM %(base)s
ENV PYTHONDONTWRITEBYTECODE=1 PYTHONUNBUFFERED=1
RUN useradd --system --uid %(uid)d --no-create-home tara && mkdir -p /app /data && chown tara /data
WORKDIR /app
COPY tara_cloud/ /app/tara_cloud/
%(pip)sUSER tara
EXPOSE %(port)d
HEALTHCHECK --interval=30s --timeout=5s --retries=3 CMD ["python", "-m", "tara_cloud.healthd", "--probe", "http://127.0.0.1:%(port)d/healthz"]
CMD ["python", "-m", "tara_cloud.healthd", "--bind", "0.0.0.0", "--port", "%(port)d", "--status-file", "/data/health.json", "--allow-any-bind"]
""" % {"base": base_image, "uid": uid, "pip": pip, "port": port}


def compose(tailnet_ip, data_dir="/srv/tara-minio", minio_image="minio/minio:latest", health_port=8787, minio_port=9000):
    ip, data_dir, minio_image = _tailnet_ip(tailnet_ip), _path(data_dir, "data_dir"), _image(minio_image)
    health_port, minio_port = _port(health_port), _port(minio_port)
    return """# T.A.R.A. self-hosted storage: MinIO + health endpoint, published ONLY on the tailnet address %(ip)s.
# Put MINIO_ROOT_USER / MINIO_ROOT_PASSWORD in a chmod 600 .env file next to this file; compose refuses to start without them.
# PIN minio_image to a release tag. The MinIO healthcheck command is unverified on your image: adjust if needed.
services:
  minio:
    image: %(img)s
    command: server /data
    environment:
      MINIO_ROOT_USER: "%(d)s{MINIO_ROOT_USER:?set in .env}"
      MINIO_ROOT_PASSWORD: "%(d)s{MINIO_ROOT_PASSWORD:?set in .env}"
    ports:
      - "%(ip)s:%(mport)d:9000"
    volumes:
      - "%(data)s:/data"
    healthcheck:
      test: ["CMD", "mc", "ready", "local"]
      interval: 30s
      timeout: 5s
      retries: 3
    security_opt:
      - no-new-privileges:true
    restart: unless-stopped
  tara-cloud-health:
    build: .
    env_file: ./tara-cloud.env
    ports:
      - "%(ip)s:%(hport)d:%(hport)d"
    volumes:
      - tara-cloud-state:/data
    read_only: true
    tmpfs:
      - /tmp
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges:true
    depends_on:
      minio:
        condition: service_healthy
    restart: unless-stopped
volumes:
  tara-cloud-state: {}
""" % {"ip": ip, "img": minio_image, "mport": minio_port, "data": data_dir, "hport": health_port, "d": "$"}
