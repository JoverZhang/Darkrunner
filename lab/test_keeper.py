"""Exercise one authorized local reader without importing third-party software."""

from types import SimpleNamespace
import unittest

from keeper import read_scope


class RestrictedReader(unittest.TestCase):
    def setUp(self):
        self.calls = []
        self.frames = []
        self.writer = SimpleNamespace(emit=lambda name, **fields: self.frames.append(name))
        self.request = SimpleNamespace(source="wechat", page_size=200,
                                       scopes=[SimpleNamespace(account_id="test-account")])

        def open_reader(**options):
            self.calls.append(options)
            return object()

        def read_page(reader, **options):
            self.assertIs(options["scope"], self.request.scopes[0])
            self.assertIs(options["request"], self.request)
            return 1, 0

        self.api = SimpleNamespace(
            qq_db=SimpleNamespace(QQDBReader=open_reader),
            wechat_db=SimpleNamespace(WeChatDBReader=open_reader),
            _qq_message_stream_scope=read_page, _wechat_message_stream_scope=read_page,
            _MessageStreamTotals=dict,
        )

    def test_both_readers_require_a_provisioned_account(self):
        for app in ("wechat", "qq"):
            self.request.source = app
            self.frames.clear()
            read_scope(self.api, app, self.request, self.writer, lambda: False)
            args = self.calls[-1]
            self.assertIs(args["allow_live_key_extract"], False)
            self.assertEqual(args["account_id"], "test-account")
            self.assertEqual(str(args["data_root"]),
                             "/source/xwechat_files" if app == "wechat" else "/source/.config/QQ")
            self.assertEqual(self.frames, ["ready", "scope_begin", "scope_end", "complete"])

    def test_missing_authorization_has_no_retry_or_success_frame(self):
        def unavailable(**options):
            self.calls.append(options)
            raise PermissionError

        self.api.wechat_db.WeChatDBReader = unavailable
        with self.assertRaises(PermissionError):
            read_scope(self.api, "wechat", self.request, self.writer, lambda: False)
        self.assertEqual(len(self.calls), 1)
        self.assertIs(self.calls[0]["allow_live_key_extract"], False)
        self.assertNotIn("complete", self.frames)

    def test_wrong_platform_extra_scope_and_cancel_stop_before_open(self):
        for app, count, cancelled in (("qq", 1, False), ("wechat", 1, True), ("wechat", 2, False)):
            with self.subTest(app=app, count=count, cancelled=cancelled):
                self.request.scopes = self.request.scopes[:1] * count
                with self.assertRaises(ValueError):
                    read_scope(self.api, app, self.request, self.writer, lambda: cancelled)
                self.assertFalse(self.calls)
                self.assertFalse(self.frames)
