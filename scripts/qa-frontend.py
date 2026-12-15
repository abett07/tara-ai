#!/usr/bin/env python3
"""Deterministic Rune screenshot/semantic inventory. Uses only synthetic fixtures."""
import argparse, collections, json, pathlib, re, subprocess, sys
root=pathlib.Path(__file__).resolve().parent.parent
p=argparse.ArgumentParser()
p.add_argument('--out', default='target/frontend-qa')
p.add_argument('--binary', default='target/debug/muse-inspired')
p.add_argument('--quick',action='store_true')
a=p.parse_args()
out=root/a.out
out.mkdir(parents=True,exist_ok=True)
binary=root/a.binary
source=(root/'src/lib.rs').read_text()
scenes=re.findall(r'\(\s*"([^"]+)"\s*,\s*\|',source)
assert len(scenes)==len(set(scenes)), 'Duplicate scene registration'
if a.quick: scenes=['empty','search','bots','bot-details','bot-computer','shortcuts','settings','reply','message-menu']
sizes=[(390,900),(1024,900),(1440,900)] if not a.quick else [(390,900),(1440,900)]
inventory={}
errors=[]
for theme in ('light','dark'):
 for w,h in sizes:
  for scene in ['chat']+scenes:
   name=f'{theme}-{w}-{scene}'
   args=[str(binary),'--theme',theme,'--size',f'{w}x{h}','--scale','1','--snap',str(out/(name+'.png')),'--tree',str(out/(name+'.json'))]
   if scene!='chat': args+=['--scene',scene]
   try:
    result=subprocess.run(args,cwd=root,capture_output=True,timeout=35)
    if result.returncode: raise RuntimeError(result.stderr.decode(errors='replace')[-400:])
    j=json.loads((out/(name+'.json')).read_text())
    if not (out/(name+'.png')).stat().st_size: raise RuntimeError('empty screenshot')
    found=[]
    def walk(x, path=(), ancestors=()):
     if isinstance(x,dict):
      raw=x.get('key')
      if raw: path=path+(raw,); ancestors=ancestors+((raw,x.get('bounds')),)
      if 'click' in x.get('actions',[]):
       # Rune Kit text-input internals share "value/input" within a
       # component; the public parent key identifies each actual control.
       key=path[-3] if raw=='input' and len(path)>=3 and path[-2]=='value' else raw
       bounds=x.get('bounds')
       if raw=='input' and len(ancestors)>=3 and ancestors[-3][1]: bounds=ancestors[-3][1]
       found.append({'key':key,'path':'/'.join(path),'name':x.get('name'),'role':x.get('role'),'bounds':bounds,'inner_bounds':x.get('bounds')})
      for ch in x.get('children',[]):walk(ch,path,ancestors)
     elif isinstance(x,list):
      for v in x:walk(v,path)
    walk(j.get('accessibility',{}))
    keys=[x['key'] for x in found if x['key']]
    dup=[key for key,count in collections.Counter(keys).items() if count>1]
    inventory[name]={'clickable':len(found),'keyed':len(keys),'unkeyed':len(found)-len(keys),'duplicate_keys':dup,'controls':found}
    print(name,len(found),'clickable',flush=True)
   except Exception as exc:
    errors.append({'scene':name,'error':str(exc)})
summary={'renders':len(inventory),'failures':errors,'distinct_keyed_controls':len({c['key'] for r in inventory.values() for c in r['controls'] if c['key']}),'unkeyed_instances':sum(r['unkeyed'] for r in inventory.values()),'duplicate_key_scenes':[name for name,r in inventory.items() if r['duplicate_keys']],'note':'Inventory is not interaction coverage. Scroll/clipping, external OS dialogs and every callback need additional workflow tests.'}
# Literal-key mentions in Runtime tests are a conservative audit aid, not proof
# of behavioral coverage. Dynamically generated IDs require explicit test mapping.
tests=(root/'src/view.rs').read_text()
mentions=set(re.findall(r'"([a-z][a-z0-9-]+)"',tests.split('#[cfg(test)]',1)[-1]))
controls={c['key'] for r in inventory.values() for c in r['controls'] if c['key']}
summary['literal_test_key_mentions']=len(controls & mentions)
summary['keys_without_literal_test_mention']=sorted(controls - mentions)
summary['note']+=' Literal mentions are not assertions; dynamic-key tests may cover additional controls.'
(out/'inventory.json').write_text(json.dumps(inventory,indent=2))
(out/'summary.json').write_text(json.dumps(summary,indent=2))
print(json.dumps(summary,indent=2))
sys.exit(bool(errors or summary['duplicate_key_scenes']))
