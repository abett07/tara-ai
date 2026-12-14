"""Offline fixture only: no executable launch, real host probes, sockets or credentials."""
class Denied(Exception):
    pass


from dataclasses import dataclass
@dataclass(frozen=True)
class Review:
    version: str
    engine_sha: str
    model_sha: str
    model_bytes: int
    endpoint: str
    model: str
    min_ram: int
    max_gpu: int

@dataclass(frozen=True)
class Observed:
    version: str
    engine_sha: str
    model_sha: str
    model_bytes: int
    endpoint: str
    model: str
    mem_available: int
    gpu_total: int
    gpu_requested: int
    swap_total: int
    swap_free: int
    listener_present: bool
    fixture_slot: bool


def admit(r, o):
    import re
    if type(r) is not Review or type(o) is not Observed:
        raise Denied("invalid fixture context")
    numbers=(r.model_bytes,r.min_ram,r.max_gpu,o.model_bytes,o.mem_available,
             o.gpu_total,o.gpu_requested,o.swap_total,o.swap_free)
    if any(type(x) is not int or x<=0 for x in numbers):
        raise Denied("invalid fixture resource metadata")
    if r.version not in ("0.1.79","0.1.77") or o.version!=r.version:
        raise Denied("engine identity")
    for expected,actual in ((r.engine_sha,o.engine_sha),(r.model_sha,o.model_sha)):
        if type(expected) is not str or not re.fullmatch(r"[0-9a-f]{64}",expected) or actual!=expected:
            raise Denied("unmatched reviewed digest")
    if r.model_bytes!=11489329152 or o.model_bytes!=r.model_bytes:
        raise Denied("model size mismatch")
    if r.endpoint!="http://127.0.0.1:18094/v1" or o.endpoint!=r.endpoint or r.model!="qwen4-35b-a3b-compact" or o.model!=r.model:
        raise Denied("reserved route")
    if o.mem_available<max(6000000,r.min_ram) or o.swap_free>o.swap_total or o.swap_free*10<=o.swap_total:
        raise Denied("resource guard")
    if o.gpu_requested>min(o.gpu_total,r.max_gpu):
        raise Denied("GPU budget")
    if o.listener_present is not False or o.fixture_slot is not True:
        raise Denied("fixture slot unavailable")
    return "SCOPED_FIXTURE_ADMISSION_ONLY"
