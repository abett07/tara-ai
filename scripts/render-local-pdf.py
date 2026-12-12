"""Fixed local renderer. Inert JSON text in, bounded PDF bytes out."""
import io
import json
import resource
import sys

LIMIT = 2 * 1024 * 1024
resource.setrlimit(resource.RLIMIT_CPU, (12, 12))
resource.setrlimit(resource.RLIMIT_AS, (1024**3, 1024**3))
resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
import gi
import cairo
gi.require_foreign("cairo")
gi.require_version("Pango", "1.0")
gi.require_version("PangoCairo", "1.0")
from gi.repository import Pango, PangoCairo

class BoundedBuffer(io.BytesIO):
    def write(self, b):
        if self.tell() + len(b) > LIMIT:
            raise ValueError("PDF output exceeds 2 MiB")
        return super().write(b)

class Renderer:
    def __init__(self, width, height):
        self.out = BoundedBuffer()
        self.w, self.h = width, height
        self.surface = cairo.PDFSurface(self.out, width, height)
        self.cr = cairo.Context(self.surface)
        self.y, self.pages = 48, 0

    def layout(self, text, width, size, bold=False):
        if not isinstance(text, str) or len(text.encode()) > 65536 or "\0" in text or width < 8:
            raise ValueError("invalid text")
        lay = PangoCairo.create_layout(self.cr)
        font = Pango.FontDescription.from_string("Sans Bold" if bold else "Sans")
        font.set_absolute_size(size * Pango.SCALE)
        lay.set_font_description(font)
        lay.set_width(int(width * Pango.SCALE))
        lay.set_wrap(Pango.WrapMode.WORD_CHAR)
        lay.set_text(text, -1)  # never markup
        if lay.get_unknown_glyphs_count():
            raise ValueError("installed fonts lack required glyphs")
        return lay

    def page(self):
        if self.pages >= 200:
            raise ValueError("page limit")
        self.cr.show_page()
        self.pages += 1
        self.y = 48

    def paragraph(self, text, size=11, bold=False, paginate=True):
        lay = self.layout(text, self.w - 96, size, bold)
        it = lay.get_iter()
        while True:
            _, logical = it.get_line_extents()
            line = it.get_line_readonly()
            _, line_box = line.get_extents()
            scale = Pango.SCALE
            step = max(size, logical.height / scale) + 3
            if step > self.h - 96:
                raise ValueError("line exceeds page")
            if self.y + step > self.h - 48:
                if not paginate:
                    raise ValueError("slide overflow")
                self.page()
            x = 48 + (logical.x - line_box.x) / scale
            baseline = self.y + (it.get_baseline() - logical.y) / scale
            self.cr.set_source_rgb(.12, .15, .2)
            self.cr.move_to(x, baseline)
            PangoCairo.show_layout_line(self.cr, line)
            self.y += step
            if not it.next_line():
                break
        self.y += 6

    def row(self, cells, width, bold=False):
        lays = [self.layout(s.replace("\r\n", "\n").replace("\r", "\n"), width-8, 9, bold) for s in cells]
        height = max(16, max(l.get_size()[1]/Pango.SCALE + 10 for l in lays))
        return lays, height

    def draw_row(self, row, width):
        lays, height = row
        for i, lay in enumerate(lays):
            x = 48 + i * width
            self.cr.set_source_rgb(.72, .76, .8)
            self.cr.set_line_width(.5)
            self.cr.rectangle(x, self.y, width, height)
            self.cr.stroke()
            self.cr.set_source_rgb(.12, .15, .2)
            self.cr.move_to(x+4, self.y+4)
            PangoCairo.show_layout(self.cr, lay)
        self.y += height

    def table(self, t):
        self.paragraph(t["title"], 22, True)
        self.paragraph("Saved local table revision " + str(t["revision"]))
        cols, rows = t["columns"], t["rows"]
        if not 1 <= len(cols) <= 16 or len(rows) > 200 or any(len(row) != len(cols) for row in rows):
            raise ValueError("invalid table")
        width = (self.w - 96) / len(cols)
        head = self.row(cols, width, True)
        if head[1] > self.h - 96:
            raise ValueError("header exceeds page")
        if self.y + head[1] > self.h - 48:
            self.page()
        self.draw_row(head, width)
        for cells in rows:
            row = self.row(cells, width)
            if row[1] + head[1] > self.h - 96:
                raise ValueError("table row exceeds page")
            if self.y + row[1] > self.h - 48:
                self.page()
                self.draw_row(head, width)
            self.draw_row(row, width)

    def finish(self):
        self.page()
        self.surface.finish()
        return self.out.getvalue()

def render(data):
    kind, content = data["type"], data["content"]
    if kind == "Document":
        r = Renderer(612, 792)
        r.paragraph(content["title"], 24, True)
        for b in content["blocks"]:
            if b["kind"] == "Heading":
                r.paragraph(b["text"], 16, True)
            elif b["kind"] == "Bullet":
                r.paragraph("• " + b["text"])
            else:
                r.paragraph(b["text"])
    elif kind == "Presentation":
        r = Renderer(960, 540)
        for i, s in enumerate(content["slides"]):
            if i:
                r.page()
            r.paragraph(s["title"], 30, True, False)
            for b in s["bullets"]:
                r.paragraph("• " + b, 21, False, False)
    elif kind == "Table":
        r = Renderer(612, 792)
        r.table(content)
    else:
        raise ValueError("unsupported document")
    return r.finish()

def main():
    raw = sys.stdin.buffer.read(4*1024*1024+1)
    if len(raw) > 4*1024*1024:
        raise ValueError("input limit")
    pdf = render(json.loads(raw))
    if len(pdf) > LIMIT or not pdf.startswith(b"%PDF-"):
        raise ValueError("invalid PDF")
    sys.stdout.buffer.write(pdf)

if __name__ == "__main__":
    try:
        main()
    except Exception:
        # No artifact content or paths in error output.
        sys.exit(1)
