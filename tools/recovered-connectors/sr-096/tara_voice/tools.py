"""Model-facing tool methods. Note what is ABSENT: no mic-on, no approval-grant, no raw shell, no network."""

class VoiceTools:
    def __init__(self, cfg, state, mic, pipeline, actions):
        self.cfg, self.state, self.mic, self.pipe, self.actions = cfg, state, mic, pipeline, actions

    def status(self):
        p = self.pipe
        return {"enabled": self.cfg.enabled, "state": self.state.state, "mic_on": self.mic.is_on(),
                "mic_seconds_left": self.mic.seconds_left(), "stt": getattr(p.stt, "name", None),
                "tts": getattr(p.tts, "name", None), "wake_word": bool(self.cfg.wake_phrase or p.wake_detector),
                "actions_enabled": self.cfg.actions_enabled, "audio_retained": False,
                "recent_events": self.state.recent(10)}

    def listen(self, mode="vad", max_seconds=None, lang=None):
        return self.pipe.listen(mode=mode, max_seconds=max_seconds, lang=lang)

    def listen_for_wake(self, max_seconds=None, lang=None):
        return self.pipe.listen_for_wake(lang=lang, max_seconds=max_seconds)

    def transcribe_file(self, path, lang=None):
        return self.pipe.transcribe_file(path, lang)

    def analyze_file(self, path):
        return self.pipe.analyze_file(path)

    def speak(self, text, lang=None):
        return self.pipe.speak(text, lang)

    def mic_off(self):
        return {"was_on": self.mic.disable("requested by agent")}

    def propose_action(self, tool, args=None, heard=None):
        return self.actions.propose(tool, args, heard)

    def show_action(self, draft_id):
        return self.actions.show(draft_id)

    def discard_action(self, draft_id):
        return self.actions.discard(draft_id)

    def apply_action(self, draft_id, approval=None):
        return self.actions.apply(draft_id, approval)
