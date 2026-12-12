#!/usr/bin/python3
"""Fixed local Pango/Cairo exporter. JSON text only: no HTML, markup, links or file paths."""
import io,json,sys
import gi
gi.require_foreign('cairo')
gi.require_version('Pango','1.0')
gi.require_version('PangoCairo','1.0')
from gi.repository import Pango,PangoCairo
import cairo
LIMIT=2*1024*1024
class Bounded(io.BytesIO):
    def write(self,b):
        if self.tell()+len(b)>LIMIT:raise ValueError('PDF output bound')
        return super().write(b)
raw=sys.stdin.buffer.read(256*1024+1)
if len(raw)>256*1024:raise ValueError('PDF input bound')
d=json.loads(raw)
if set(d)!={'type','content'} or d['type'] not in ('Document','Presentation','Table'):raise ValueError('content')
slide=d['type']=='Presentation';w,h=(960,540) if slide else (612,792)
out=Bounded();surface=cairo.PDFSurface(out,w,h);ctx=cairo.Context(surface)
# Stable synthetic metadata; user data is only literal page content.
surface.set_metadata(cairo.PDF_METADATA_CREATOR,'T.A.R.A. local Pango/Cairo exporter')
y=48;pages=1

def page():
    global y,pages
    if pages>=200:raise ValueError('page bound')
    ctx.show_page();y=48;pages+=1

def text(s,size,bold=False):
    global y
    if not isinstance(s,str) or len(s.encode())>65536:raise ValueError('text bound')
    layout=PangoCairo.create_layout(ctx)
    font=Pango.FontDescription.from_string(('DejaVu Sans Bold ' if bold else 'DejaVu Sans ')+str(size))
    layout.set_font_description(font);layout.set_width((w-96)*Pango.SCALE)
    layout.set_wrap(Pango.WrapMode.WORD_CHAR);layout.set_text(s,-1)
    if layout.get_unknown_glyphs_count():raise ValueError('font coverage unavailable')
    # Render measured lines without clipping a paragraph across a page boundary.
    iterator=layout.get_iter();origin=0
    while True:
        line=iterator.get_line_readonly();ink,logical=iterator.get_line_extents()
        step=max(size+5,logical.height/Pango.SCALE+4)
        if y+step>h-42:
            if slide:raise ValueError('slide overflow')
            page()
        ctx.move_to(48,y+iterator.get_baseline()/Pango.SCALE-logical.y/Pango.SCALE)
        ctx.set_source_rgb(.12,.15,.20);PangoCairo.show_layout_line(ctx,line);y+=step
        if not iterator.next_line():break
    y+=8

c=d['content']
if d['type']=='Table':
    columns=c['columns'];rows=c['rows']
    if not 1<=len(columns)<=8 or len(rows)>500 or any(len(r)!=len(columns) for r in rows):raise ValueError('table bounds')
    text(c['title'],20,True)
    col_width=(w-96)/len(columns)
    def row(cells,header=False):
        global y
        layouts=[];height=0
        for cell in cells:
            if not isinstance(cell,str) or len(cell.encode())>8192:raise ValueError('cell bound')
            layout=PangoCairo.create_layout(ctx);layout.set_width(int((col_width-12)*Pango.SCALE))
            layout.set_font_description(Pango.FontDescription.from_string('DejaVu Sans Bold 10' if header else 'DejaVu Sans 10'))
            layout.set_wrap(Pango.WrapMode.WORD_CHAR);layout.set_text(cell,-1)
            if layout.get_unknown_glyphs_count():raise ValueError('font coverage unavailable')
            height=max(height,layout.get_pixel_size()[1]+12);layouts.append(layout)
        if height>h-160:raise ValueError('table row overflow')
        if y+height>h-42:
            page()
            if not header:row(columns,True)
            if y+height>h-42:raise ValueError('table row overflow')
        for i,layout in enumerate(layouts):
            x=48+i*col_width
            ctx.set_source_rgb(.87,.91,.95) if header else ctx.set_source_rgb(1,1,1)
            ctx.rectangle(x,y,col_width,height);ctx.fill_preserve();ctx.set_source_rgb(.5,.55,.6);ctx.set_line_width(.5);ctx.stroke()
            ctx.set_source_rgb(.12,.15,.20);ctx.move_to(x+6,y+6);PangoCairo.show_layout(ctx,layout)
        y+=height
    row(columns,True)
    for r in rows:row(r)
elif slide:
    if not 1<=len(c['slides'])<=30:raise ValueError('slides')
    for i,s in enumerate(c['slides']):
        if i:page()
        text(s['title'],26,True)
        for b in s['bullets']:text('• '+b,18)
else:
    if len(c['blocks'])>100:raise ValueError('blocks')
    text(c['title'],20,True)
    for b in c['blocks']:
        if b['kind'] not in ('Heading','Paragraph','Bullet'):raise ValueError('block')
        text(('• ' if b['kind']=='Bullet' else '')+b['text'],15 if b['kind']=='Heading' else 11,b['kind']=='Heading')
surface.finish();sys.stdout.buffer.write(out.getvalue())
