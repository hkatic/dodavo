"""A speech server that says nothing, so that Orca presents speech without any sound."""

from orca import speechserver


class SpeechServer(speechserver.SpeechServer):
    @staticmethod
    def get_factory_name():
        return "Silent"

    @staticmethod
    def get_speech_servers():
        server = SpeechServer.get_speech_server()
        return [server] if server else []

    def __init__(self, server_id=""):
        super().__init__(server_id or speechserver.SpeechServer.DEFAULT_SERVER_ID)
        speechserver.SpeechServer._active_servers[self._id] = self

    def get_voice_families(self):
        return []

    def get_voice_family(self):
        return speechserver.VoiceFamily({})

    def set_voice_family(self, family):
        pass

    def speak_character(self, character, acss=None, **kwargs):
        pass

    def speak_key_event(self, event, acss=None):
        pass

    def speak(self, text=None, acss=None, **kwargs):
        pass

    def say_all(self, *args, **kwargs):
        pass

    def set_default_voice(self, default_voice):
        pass

    def update_capitalization_style(self, style):
        pass

    def update_punctuation_level(self, level):
        pass

    def stop(self):
        pass

    def shutdown(self):
        speechserver.SpeechServer._active_servers.pop(self._id, None)

    def reset(self):
        pass

    def is_responsive(self, timeout=2.0):
        return True

    def get_output_module(self):
        return ""

    def set_output_module(self, module_id):
        pass

    def list_output_modules(self):
        return ()
