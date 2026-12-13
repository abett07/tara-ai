# tara-voice (T.A.R.A. SR-096, ASSUMED scope)

> **ASSUMPTION - please map to the real SR-096 text.** The exact text of SR-096 was NOT available to me (the T.A.R.A.
> repo is private and the mailbox never defined it). I only know it as "SR-096 voice" from Muse's missing-requirements
> list, grouped as "local voice". I ASSUMED: a **local-only voice pipeline** - push-to-talk or optional wake-word
> capture, local energy VAD, local speech-to-text, local text-to-speech, pluggable engines. No other requirement IDs
> are claimed. Muse: tell me what to change.

Standard library only (Python >= 3.9). No network code, no telemetry, no accounts, no cloud STT/TTS.
Tests need no models and no audio devices (synthetic audio + fake engines).

## Privacy rules built in
* Master switch `enabled=False`; **mic OFF by default**. Only human-facing code can turn it on
  (`voice.mic.enable()`); the model-facing registry has no mic-on tool, only `voice_mic_off`.
* Mic auto-expires (default 120 s, max 900 s) and is **one-shot**: it turns off after each capture.
* Listening state (off / idle / listening / processing / speaking / error) is visible via `voice_status` and an
  optional `log` callback. Logs hold states and reasons only - never audio or transcripts.
* Audio exists only in RAM and in a private temp dir (0700 dir, 0600 files) deleted right after the engine call,
  even on errors. Nothing is persisted. Point `PrivateTemp(base="/dev/shm")` at tmpfs to keep it off disk
  (also spares a Pi's SD card).
* Engines must declare `offline = True`; URLs in engine arguments are refused; the default runner uses no shell,
  an argv list, text on stdin (not argv), and a scrubbed environment (no proxies, `HF_HUB_OFFLINE=1`).
* Caps: capture seconds, WAV bytes and duration, transcript chars, TTS chars/seconds, engine output bytes, timeouts.
* Transcripts are **untrusted**: sanitised (control/bidi/zero-width chars removed) and returned as
  `{"untrusted": true, "source": "voice-stt", "notice": ..., "transcript": ...}`.
* Voice can **propose** an action (local draft) but never approve one. Applying needs a token granted by a human UI
  (reference `ApprovalGate`: bound to draft id + content hash + action, single use, expires <= 600 s) and the
  approver must return the literal `True`. A token that appears in recent voice input is rejected.
  Actions are off by default and limited to an allow-list of tool names.
* Speaking turns the mic off first (half duplex) and redacts secret-looking text.

## Modules
wav (pure-Python WAV read/write, 8/16/24/32-bit, mixdown, linear resample), vad (adaptive energy VAD with hysteresis,
pre-roll, hangover, streaming), state (listening state + mic switch), tmp (private temp), text (sanitise/untrusted wrap),
engines (whisper.cpp, Piper, espeak-ng, aplay adapters + callable adapters + safe runner), capture (arecord source,
synthetic source), pipeline (listen / wake / files / speak), actions + drafts (approval pattern), tools + registry
(11 model-facing tools), synth (test audio).

## Tools
voice_status, voice_listen (vad|ptt), voice_listen_for_wake, voice_transcribe_file, voice_analyze_file, voice_speak,
voice_mic_off, voice_propose_action, voice_show_action, voice_discard_action, voice_apply_action.

## Quick start
```python
from tara_voice import create_voice, VoiceConfig, call_tool
from tara_voice.engines import WhisperCppStt, PiperTts, AplayPlayer
from tara_voice.capture import ProcessSource

v = create_voice(
    VoiceConfig(enabled=True, language="en", audio_dirs=("/home/me/audio",)),
    stt=WhisperCppStt("/opt/whisper.cpp/build/bin/whisper-cli", "/opt/models/ggml-base.en.bin"),
    tts=PiperTts("/opt/piper/piper", "/opt/voices/en_US-lessac-medium.onnx"),
    player=AplayPlayer(),
    source_factory=lambda rate: ProcessSource(rate))        # arecord, opened only while the mic is on
v.mic.enable()                      # HUMAN action (button/hotkey), not a model tool
print(call_tool(v.registry, "voice_listen", {"mode": "vad"}))
```
faster-whisper / Vosk run in your own process through `CallableStt`, for example:
`CallableStt(lambda path, lang: " ".join(s.text for s in fw_model.transcribe(path, language=lang)[0]), "faster-whisper")`.

## Engine suggestions (estimates, not measured here)
* Laptop (RTX 4050 6 GB): faster-whisper small/medium on GPU or whisper.cpp with CUDA; Piper or espeak-ng for TTS.
  ESTIMATE: STT of a 5 s utterance well under 1 s on GPU, 1-3 s on CPU with a base model; RAM under ~2 GB.
* Raspberry Pi 4 (8 GB): whisper.cpp tiny.en/base.en int8 or Vosk small; Piper low/medium voice.
  ESTIMATE: base.en roughly 1-2x real time on the Pi (so 5-10 s for 5 s of speech), tiny.en faster; RAM ~0.5-1 GB.
* The energy VAD is pure Python: ESTIMATE ~0.15 s CPU per 10 s of 16 kHz audio on the laptop, several times that on a Pi.

## Limits and open issues
* The exact SR-096 text is unknown (see top). Wake-word by STT runs STT on every loud segment (CPU cost); an injected
  `wake_detector` (e.g. openWakeWord) is recommended and not bundled.
* Energy VAD detects loudness, not speech: music/TV can trigger it. Linear resampling has no anti-alias filter.
* arecord/aplay/Piper/whisper.cpp command lines were NOT run against real binaries; adapters are tested against a
  fake runner only. No live microphone, speaker or model test was done.
* A human UI (mic button, approval prompt) and G2 routines wiring are not built. A spoken-aloud approval cannot work
  by design; confirmation must come from the UI.
* Speaker identity is not verified: anyone near the mic is the user. Mic auto-off and the approval gate are the controls.
* `subprocess_runner` buffers engine output in memory before the size check (bounded by the engine and the timeout).
* Local STT/TTS output quality for Telugu or other languages depends on the model chosen; not evaluated.

## Tests
`python3 -m unittest discover -s tests -t .`
