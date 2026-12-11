#!/usr/bin/env python3
"""Smoke-test an isolated native fixture using Rune's revision-fenced inspector."""
import argparse,json,pathlib,subprocess
p=argparse.ArgumentParser()
p.add_argument('--socket',required=True)
p.add_argument('--out',default='target/qa-tools/live')
a=p.parse_args()
out=pathlib.Path(a.out);out.mkdir(parents=True,exist_ok=True)
def run(*args):
    r=subprocess.run(['rune','inspect',*args,'--socket',a.socket],capture_output=True,text=True,timeout=15)
    if r.returncode:raise RuntimeError(r.stdout+r.stderr)
    return r.stdout
def tree():return json.loads(run('tree'))
def keys(j):
    result=set()
    def walk(n):
        if 'key' in n:result.add(n['key'])
        for c in n.get('children',[]):walk(c)
    walk(j['tree']['accessibility']);return result
def click(key,expected):
    for _ in range(4):
        run('wait','--idle','--timeout','5')
        j=tree()
        assert key in keys(j),key
        try:r=json.loads(run('action','--revision',str(j['revision']),'--key',key,'click'))
        except RuntimeError as err:
            if 'revision' not in str(err).lower():raise
            continue
        assert r['dispatched'],key
        run('wait','--idle','--timeout','5')
        assert expected in keys(tree()),f'{expected} missing after {key}'
        print(f'PASS {key} -> {expected}',flush=True)
        return
    raise RuntimeError('revision race persists: '+key)
for key,expected in [('bots','bot-directory'),('create-bot','bot-name'),('bot-back','bot-directory'),('bot-0','bot-details'),('bot-computer-card','bot-computer'),('bot-back','bot-details'),('bot-chat','message-input'),('settings','settings-page'),('settings-shortcuts','shortcuts-panel'),('shortcuts-close','settings-page'),('dialog-cancel','message-input')]:
    click(key,expected)
    if expected in ('bot-computer','shortcuts-panel'):
        run('snap',str(out/(expected+'.png')))
print('11 native transitions passed')
