import unittest

from tara_notion.content import (block_text, blocks_to_text, build_properties, database_summary, page_properties,
                                 page_summary, page_title, property_value, rich_text, text_to_blocks, truncate, wrap)
from tests.helpers import block, page, rt

F = chr(96) * 3


class TestRichText(unittest.TestCase):
    def test_join_and_links(self):
        self.assertEqual(rich_text([rt("a"), rt("b", "https://x.io")]), "ab (https://x.io)")
        self.assertEqual(rich_text([rt("a", "a")]), "a")

    def test_fallbacks(self):
        self.assertEqual(rich_text([{"text": {"content": "hi"}}]), "hi")
        self.assertEqual(rich_text(None), "")
        self.assertEqual(rich_text(["junk", 5, {}]), "")


class TestBlocks(unittest.TestCase):
    def test_simple_types(self):
        cases = [(block("paragraph", "p"), "p"), (block("heading_1", "h"), "# h"), (block("heading_3", "h"), "### h"),
                 (block("bulleted_list_item", "b"), "- b"), (block("quote", "q"), "| q"), (block("toggle", "t"), "> t"),
                 (block("to_do", "x", checked=True), "[x] x"), (block("to_do", "x", checked=False), "[ ] x"),
                 (block("code", "print(1)", language="python"), F + "python\nprint(1)\n" + F),
                 (block("callout", "c", icon={"emoji": "!"}), "[callout !] c")]
        for b, want in cases:
            self.assertEqual(block_text(b), want)

    def test_special(self):
        self.assertEqual(block_text({"type": "divider", "divider": {}}), "---")
        self.assertEqual(block_text({"type": "child_page", "child_page": {"title": "T"}}), "[child page: T]")
        self.assertEqual(block_text({"type": "bookmark", "bookmark": {"url": "https://u"}}), "[bookmark: https://u]")
        self.assertEqual(block_text({"type": "equation", "equation": {"expression": "e=mc2"}}), "$$ e=mc2 $$")
        self.assertEqual(block_text({"type": "wibble", "wibble": {}}), "[unsupported block: wibble]")
        self.assertIsNone(block_text({"type": "column_list", "column_list": {}}))
        self.assertIsNone(block_text("junk"))

    def test_files_never_output_signed_urls(self):
        b = {"type": "image", "image": {"type": "file", "file": {"url": "https://s3.amazonaws.com/x?sig=SECRET"},
                                         "caption": [rt("a cat")]}}
        s = block_text(b)
        self.assertEqual(s, "[image: a cat]")
        self.assertNotIn("SECRET", s)
        self.assertEqual(block_text({"type": "pdf", "pdf": {}}), "[pdf]")

    def test_numbering_resets(self):
        bl = [block("numbered_list_item", "a"), block("numbered_list_item", "b"), block("paragraph", "x"),
              block("numbered_list_item", "c")]
        self.assertEqual(blocks_to_text(bl).split("\n"), ["1. a", "2. b", "x", "1. c"])

    def test_nested_children_indented(self):
        kids = {"p": [block("paragraph", "child", bid="k")]}
        top = [block("bulleted_list_item", "parent", bid="p", has_children=True)]
        out = blocks_to_text(top, lambda b: kids.get(b["id"]))
        self.assertEqual(out, "- parent\n  child")

    def test_table(self):
        row = {"type": "table_row", "table_row": {"cells": [[rt("a")], [rt("b")]]}, "id": "r", "has_children": False}
        tbl = {"type": "table", "table": {}, "id": "t", "has_children": True}
        self.assertEqual(blocks_to_text([tbl], lambda b: [row, row]), "a\tb\na\tb")

    def test_budget_and_depth(self):
        many = [block("paragraph", "l%d" % i) for i in range(10)]
        out = blocks_to_text(many, _budget=[3])
        self.assertEqual(out.split("\n"), ["l0", "l1", "l2", "[more blocks omitted]"])
        deep = lambda b: [block("paragraph", "d", bid="z", has_children=True)]
        top = [block("paragraph", "top", has_children=True)]
        self.assertEqual(len(blocks_to_text(top, deep, max_depth=2).split("\n")), 3)

    def test_multiline_code_indent(self):
        top = [block("toggle", "t", bid="t", has_children=True)]
        out = blocks_to_text(top, lambda b: [block("code", "a\nb", language="")])
        self.assertTrue(all(l.startswith("  ") for l in out.split("\n")[1:]))


class TestProperties(unittest.TestCase):
    def test_types(self):
        cases = [
            ({"type": "title", "title": [rt("T")]}, "T"), ({"type": "rich_text", "rich_text": [rt("r")]}, "r"),
            ({"type": "number", "number": 3}, 3), ({"type": "checkbox", "checkbox": True}, True),
            ({"type": "select", "select": {"name": "S"}}, "S"), ({"type": "select", "select": None}, None),
            ({"type": "status", "status": {"name": "Done"}}, "Done"),
            ({"type": "multi_select", "multi_select": [{"name": "a"}, {"name": "b"}]}, ["a", "b"]),
            ({"type": "date", "date": {"start": "2026-01-01", "end": None}}, "2026-01-01"),
            ({"type": "date", "date": {"start": "2026-01-01", "end": "2026-01-02"}}, {"start": "2026-01-01", "end": "2026-01-02"}),
            ({"type": "people", "people": [{"name": "Ann"}, {"id": "x"}]}, ["Ann", "(unnamed)"]),
            ({"type": "url", "url": "https://u"}, "https://u"),
            ({"type": "relation", "relation": [{"id": "r1"}]}, ["r1"]),
            ({"type": "files", "files": [{"name": "f.pdf", "file": {"url": "https://signed"}}]}, ["f.pdf"]),
            ({"type": "formula", "formula": {"type": "string", "string": "fx"}}, "fx"),
            ({"type": "formula", "formula": {"type": "number", "number": 2}}, 2),
            ({"type": "rollup", "rollup": {"type": "number", "number": 9}}, 9),
            ({"type": "rollup", "rollup": {"type": "array", "array": [{"type": "number", "number": 1}]}}, [1]),
            ({"type": "unique_id", "unique_id": {"prefix": "TASK", "number": 4}}, "TASK-4"),
            ({"type": "created_by", "created_by": {"name": "Bo"}}, "Bo"),
            ({"type": "weird", "weird": 1}, None), ("junk", None),
        ]
        for prop, want in cases:
            self.assertEqual(property_value(prop), want, prop)

    def test_page_helpers(self):
        pg = page(title="My Page", Tags={"type": "multi_select", "multi_select": [{"name": "x"}]})
        self.assertEqual(page_title(pg), "My Page")
        self.assertEqual(page_properties(pg), {"title": "My Page", "Tags": ["x"]})
        s = page_summary(pg)
        self.assertEqual((s["title"], s["archived"]), ("My Page", False))
        self.assertNotIn("workspace", s["parent"])

    def test_database_summary(self):
        db = {"id": "d", "title": [rt("DB")], "properties": {"Name": {"type": "title"}, "N": {"type": "number"}}}
        self.assertEqual(database_summary(db)["schema"], {"Name": "title", "N": "number"})


class TestBuilders(unittest.TestCase):
    def test_text_to_blocks(self):
        b = text_to_blocks("# Title\n\nhello\n- item\n### sub")
        self.assertEqual([x["type"] for x in b], ["heading_1", "paragraph", "bulleted_list_item", "heading_3"])
        self.assertEqual(b[0]["heading_1"]["rich_text"][0]["text"]["content"], "Title")

    def test_long_text_chunked(self):
        b = text_to_blocks("x" * 4500)
        self.assertEqual(len(b[0]["paragraph"]["rich_text"]), 3)

    def test_limits_and_types(self):
        with self.assertRaises(ValueError):
            text_to_blocks("\n".join("l%d" % i for i in range(101)))
        with self.assertRaises(ValueError):
            text_to_blocks(5)
        self.assertEqual(text_to_blocks("  \n\n "), [])

    def test_build_properties(self):
        p = build_properties({"Name": {"type": "title", "value": "N"}, "Done": {"type": "checkbox", "value": True},
                              "Cost": {"type": "number", "value": 2.5}, "S": {"type": "select", "value": "a"},
                              "T": {"type": "multi_select", "value": ["a", "b"]}, "D": {"type": "date", "value": "2026-01-01"}})
        self.assertEqual(p["Done"], {"checkbox": True})
        self.assertEqual(p["D"], {"date": {"start": "2026-01-01"}})
        self.assertEqual(p["T"]["multi_select"], [{"name": "a"}, {"name": "b"}])

    def test_build_properties_rejects(self):
        for bad in (None, {}, {"a": "x"}, {"a": {"type": "formula", "value": 1}}, {"a": {"type": "number", "value": True}},
                    {"a": {"type": "checkbox", "value": "yes"}}, {"a": {"type": "number", "value": 1, "extra": 1}},
                    {"a": {"type": "multi_select", "value": "x"}}, {"": {"type": "number", "value": 1}}):
            with self.assertRaises(ValueError, msg=bad):
                build_properties(bad)

    def test_wrap_truncate(self):
        w = wrap("notion:x", a=1)
        self.assertTrue(w["untrusted"] and "untrusted" in w["notice"] and w["a"] == 1)
        self.assertEqual(truncate("abcdef", 3), ("abc...[truncated]", True))
        self.assertEqual(truncate("ab", 3), ("ab", False))


if __name__ == "__main__":
    unittest.main()
