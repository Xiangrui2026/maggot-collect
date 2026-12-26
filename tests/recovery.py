"""Exercise the upgrade on disposable, fabricated data only."""
from contextlib import closing
import json
import os
import pathlib
import psycopg
import secrets

schema = "test_" + secrets.token_hex(16)
import subprocess
import tempfile
import time
from flow import EXE, BASE, call, wait, send

def run(root):
    proc = subprocess.Popen([str(EXE)],env={**os.environ,'TEST_SCHEMA':schema,'COLLECT_DATA':root,'COLLECT_DEV':'1','COLLECT_ORIGIN':BASE})
    for _ in range(80):
        if proc.poll() is not None:
            raise RuntimeError("test server unavailable")
        try:
            call('health')
            assert os.environ["TEST_DATABASE_URL"]
            return proc
        except OSError:
            time.sleep(.1)
    proc.terminate()
    raise AssertionError("test service failed to start")

def stop(proc):
    proc.terminate()
    proc.wait(timeout=8)

with tempfile.TemporaryDirectory() as root:
    proc=run(root)
    try:
        form=call('forms',{'title':'练习','content':'- 提交 [文件]*','output':'- 提取[提交]：学号,姓名 | 模板 {学号}_{姓名}\n- 文件：{姓名}-{学号}.{扩展名}'})['id']
        base='forms/'+form
        for name in ['许文林 202500000012345.zip','张三===123456789.pdf','王小林-001234567.pdf','刘小林_001234567.pdf','张三.zip']:
            ticket=call('fill/'+form+'/unlock',{},user='')
            assert ticket['aiFields']==[], 'A local template never sends any data to AI'
            token=ticket['token']
            send(form,token,{},[('提交',name,b'file')])
        info=wait(base+'/status',lambda s:all(r['state'] in ['done','review'] for r in s['rows']))
        rows=info['rows'][::-1]
        assert [r['state'] for r in rows]==['done']*4+['review'],info
        routes=['responses/'+r['id'] for r in rows]
        assert call(routes[4])['derived']=={'姓名':'张三'}
        call(routes[3],{'values':{'姓名':'郑同学','学号':'0099'}},method='PATCH')
    finally:
        stop(proc)
    with closing(psycopg.connect(os.environ["TEST_DATABASE_URL"])) as db:
        db.execute("SET search_path TO " + schema)
        db.execute("update responses set state='review',progress=90,derived='{}',evidence='{}' where seq<4")
        db.execute("update responses set derived=%s where seq=2",(json.dumps({'姓名':'已有值'}),))
        db.commit()
    proc=run(root)
    try:
        derived=[call(path)['derived'] for path in routes]
        assert derived==[{'姓名':'许文林','学号':'202500000012345'},{'姓名':'已有值','学号':'123456789'},{'姓名':'王小林','学号':'001234567'},{'姓名':'郑同学','学号':'0099'},{'姓名':'张三'}],derived
        assert [r['state'] for r in call(base+'/status')['rows']][::-1]==['done']*4+['review']
        print('Recovery verified. Existing values and manual edits unchanged.')
    finally:
        stop(proc)
