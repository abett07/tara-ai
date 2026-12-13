"""Page operations as small JavaScript programs run through Driver.evaluate (isolated world on CDP).

No tool exposes arbitrary script execution: the only scripts that ever run are the fixed templates below,
parameterised with json-encoded, validated values. Elements are addressed by a structural path
(tag:index>tag:index...) that is re-resolved and re-described live at action time. Scripts never read
input values, cookies or storage."""
import json
import re

from .errors import EvalError

PATH_RE = re.compile(r"^[a-z0-9\-]+:\d{1,5}(>[a-z0-9\-]+:\d{1,5}){0,60}$")

_PRELUDE = r"""
const SEL='a[href],button,input,select,textarea,summary,[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],[role=menuitem],[role=textbox],[role=combobox],[contenteditable=""],[contenteditable="true"],h1,h2,h3';
const TAGRE=/^[a-z0-9\-]+$/;
function cut(s,n){s=(s||'').toString().replace(/\s+/g,' ').trim();return s.length>n?s.slice(0,n):s;}
function pathOf(el){const parts=[];while(el&&el.nodeType===1&&el!==document.documentElement){let i=1,s=el;while((s=s.previousElementSibling))i++;const t=el.tagName.toLowerCase();if(!TAGRE.test(t))return null;parts.unshift(t+':'+i);el=el.parentElement;}return parts.length?parts.join('>'):null;}
function byPath(p){let el=document.documentElement;for(const seg of p.split('>')){const m=/^([a-z0-9\-]+):(\d+)$/.exec(seg);if(!m)return null;const c=el.children[+m[2]-1];if(!c||c.tagName.toLowerCase()!==m[1])return null;el=c;}return el;}
function roleOf(el){const r=el.getAttribute('role');if(r)return cut(r,30);const t=el.tagName.toLowerCase();const ty=(el.getAttribute('type')||'').toLowerCase();
if(t==='a')return 'link';if(t==='button'||t==='summary')return 'button';if(/^h[1-6]$/.test(t))return 'heading';if(t==='select')return 'combobox';if(t==='textarea')return 'textbox';
if(t==='input'){if(['submit','button','image','reset'].indexOf(ty)>=0)return 'button';if(ty==='checkbox')return 'checkbox';if(ty==='radio')return 'radio';return 'textbox';}return t;}
function nameOf(el){const a=n=>el.getAttribute(n)||'';const t=el.tagName.toLowerCase();const ty=a('type').toLowerCase();let n=a('aria-label');
if(!n&&el.labels&&el.labels.length)n=el.labels[0].innerText;if(!n)n=a('title');
if(!n&&t==='input'){n=(['submit','button','reset'].indexOf(ty)>=0?a('value'):'')||a('placeholder')||a('alt');}
if(!n&&t!=='input'&&t!=='select'&&t!=='textarea')n=el.innerText||el.textContent;if(!n)n=a('placeholder')||a('name');return cut(n,100);}
function formFields(el){const f=el.form||el.closest('form');if(!f)return null;const out=[];const cs=Array.prototype.slice.call(f.elements,0,60);
for(const c of cs){const g=n=>c.getAttribute?cut(c.getAttribute(n),60):'';out.push({type:g('type').toLowerCase(),name:g('name'),id:cut(c.id,60),autocomplete:g('autocomplete'),placeholder:g('placeholder'),aria:g('aria-label'),label:(c.labels&&c.labels[0])?cut(c.labels[0].innerText,60):''});}return out;}
function describe(el,withRect){const a=n=>cut(el.getAttribute(n),120);const tag=el.tagName.toLowerCase();const ty=(el.getAttribute('type')||'').toLowerCase();
const r=el.getBoundingClientRect();const cs=getComputedStyle(el);const visible=r.width>0&&r.height>0&&cs.visibility!=='hidden'&&cs.display!=='none';
const btn=tag==='button'||(tag==='input'&&['submit','image','button'].indexOf(ty)>=0);
const noedit=['checkbox','radio','submit','button','image','reset','file','range','color','hidden'];
const d={path:pathOf(el),tag:tag,type:ty,role:roleOf(el),name:nameOf(el),nameAttr:a('name'),id:a('id'),placeholder:a('placeholder'),autocomplete:a('autocomplete'),inputmode:a('inputmode'),aria:a('aria-label'),
href:tag==='a'?(el.href||''):'',disabled:!!el.disabled||el.getAttribute('aria-disabled')==='true',
editable:tag==='textarea'||(tag==='input'&&noedit.indexOf(ty)<0)||el.isContentEditable===true,visible:visible,rect:null,hit:false,form_fields:btn?formFields(el):null};
if(withRect){d.rect={x:r.x,y:r.y,w:r.width,h:r.height,vw:window.innerWidth,vh:window.innerHeight};
const cx=r.x+r.width/2,cy=r.y+r.height/2;const top=document.elementFromPoint(cx,cy);d.hit=!!top&&(top===el||el.contains(top)||top.contains(el));}
return d;}
"""


def _page(body):
    return "(function(){" + _PRELUDE + body + "})()"


def valid_path(path):
    return isinstance(path, str) and len(path) <= 1200 and bool(PATH_RE.fullmatch(path))


class PageOps:
    def __init__(self, driver):
        self.driver = driver

    def _run(self, tab, body):
        res = self.driver.evaluate(tab, _page(body))
        if not isinstance(res, (dict, bool, type(None))):
            raise EvalError("unexpected script result")
        return res

    def read_text(self, tab, max_chars):
        n = int(max_chars)
        res = self._run(tab, "return {url:location.href,title:cut(document.title,200),"
                             "text:(document.body?document.body.innerText:'').slice(0,%d)};" % (n * 2 + 1000))
        if not isinstance(res, dict) or not isinstance(res.get("text"), str):
            raise EvalError("page text unavailable")
        return res

    def snapshot(self, tab, max_elements):
        body = ("const out=[];let more=false;for(const el of document.querySelectorAll(SEL)){"
                "const ty=(el.getAttribute('type')||'').toLowerCase();if(el.tagName==='INPUT'&&ty==='hidden')continue;"
                "const d=describe(el,false);if(!d.visible||!d.path)continue;if(out.length>=%d){more=true;break;}out.push(d);}"
                "return {url:location.href,title:cut(document.title,200),elements:out,more:more};" % int(max_elements))
        res = self._run(tab, body)
        if not isinstance(res, dict) or not isinstance(res.get("elements"), list):
            raise EvalError("snapshot unavailable")
        return res

    def resolve(self, tab, path):
        """Live description (with rect, hit-test) of the element at path, or None. Scrolls it into view."""
        if not valid_path(path):
            raise EvalError("invalid element path")
        res = self._run(tab, "const el=byPath(%s);if(!el)return null;el.scrollIntoView({block:'center',inline:'center'});"
                             "return describe(el,true);" % json.dumps(path))
        return res if isinstance(res, dict) else None

    def focus(self, tab, path, clear):
        if not valid_path(path):
            raise EvalError("invalid element path")
        body = ("const el=byPath(%s);if(!el)return false;el.focus();" % json.dumps(path) +
                ("if(typeof el.select==='function'){el.select();}else{const r=document.createRange();r.selectNodeContents(el);"
                 "const s=window.getSelection();s.removeAllRanges();s.addRange(r);}" if clear else
                 "try{const n=(el.value||'').length;el.setSelectionRange(n,n);}catch(e){}") +
                "return document.activeElement===el;")
        return self._run(tab, body) is True

    def submit(self, tab, path):
        if not valid_path(path):
            raise EvalError("invalid element path")
        body = ("const el=byPath(%s);if(!el)return false;const f=el.form||el.closest('form');if(!f)return false;"
                "if(typeof f.requestSubmit==='function'){f.requestSubmit();}else{return false;}return true;" % json.dumps(path))
        return self._run(tab, body) is True
