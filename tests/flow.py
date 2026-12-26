"""Isolated HTTP acceptance test. No IAM, production data or provider calls."""
import http.client
import io
import json
import os
import pathlib
import subprocess
import tempfile
import time
import zipfile

BASE = "http://127.0.0.1:8096"
EXE = pathlib.Path(__file__).resolve().parents[1] / "backend" / "target" / "debug" / (
    "maggot-collect.exe" if os.name == "nt" else "maggot-collect")
MIB = 1024**2

def call(route, data=None, user="demo", method=None, status=200, headers=None):
    h = {"X-Collect":"1","Origin":BASE,"Cookie":"collect-dev="+user,"Content-Type":"application/json"}
    h.update(headers or {})
    b = data if type(data) is bytes or data is None else json.dumps(data).encode()
    c = http.client.HTTPConnection("127.0.0.1",8096,timeout=90)
    c.request(method or ("GET" if data is None else "POST"),"/api/"+route,b,h)
    r = c.getresponse()
    raw = r.read()
    c.close()
    assert r.status==status,(r.status,route,raw[:240])
    if "zip" in r.getheader("Content-Type",""):
        archive=zipfile.ZipFile(io.BytesIO(raw))
        assert archive.testzip() is None
        return archive
    return json.loads(raw) if raw else {}

def wait(route, predicate):
    for _ in range(300):
        obj=call(route)
        if predicate(obj):
            return obj
        time.sleep(.1)
    raise AssertionError(str(obj)[:800])

def send(form,token,answers,files,status=200):
    body=bytearray(b'--mc-test\r\nContent-Disposition: form-data; name="answers"\r\n\r\n')
    body.extend(json.dumps(answers).encode())
    for field,name,data in files:
        body.extend(f'\r\n--mc-test\r\nContent-Disposition: form-data; name="file:{field}"; filename="{name}"\r\nContent-Type: application/octet-stream\r\n\r\n'.encode())
        body.extend(data)
    body.extend(b"\r\n--mc-test--\r\n")
    return call("fill/"+form+"/submit",bytes(body),user="",headers={"Content-Type":"multipart/form-data; boundary=mc-test","X-Ticket":token},status=status)

def exercise():
    assert call("health")["ok"]
    call("forms",user="",status=401)
    call("forms",{},headers={"Origin":"https://wrong.example"},status=403)
    for u in ["demo","weak"]:
        call("admin/ai",user=u,status=403)
        call("admin/ai",{"provider":"openai","endpoint":"","model":"test","key":"test"},user=u,method="PUT",status=403)
    call("admin/ai",{"provider":"deepseek","endpoint":"","model":"test","key":"never-expose-this"},user="iam-admin",method="PUT")
    assert "never-expose-this" not in json.dumps(call("admin/ai",user="iam-admin"))
    prefs=call("admin/ai",user="iam-admin")["config"]
    assert prefs["thinking"]=="off"
    for patch in ({"thinking":"extreme"},{"model":"other"},{"endpoint":"https://other.example.com"}):
        call("admin/ai",{**prefs,"key":"",**patch},user="iam-admin",method="PUT",status=422)
    call("admin/ai",{**prefs,"key":"","thinking":"high"},user="iam-admin",method="PUT")
    assert call("admin/ai",user="iam-admin")["config"]=={**prefs,"thinking":"high"}
    call("admin/ai",user="iam-admin",method="DELETE")
    draft={"title":"测试","content":"- 方向 [单选]* A | B\n- 标签 [多选] X | Y\n- 描述 [富文本]*\n- 作业 [文件]*\n- 备注 [文本]*\n- 附件 [文件]",
           "output":"- 提取[作业]：学号,姓名 | 模板 {学号}_{姓名}\n- 表格：名单.xlsx\n- 表格：名单.csv | 编号,姓名,学号,备注\n- 文件[作业]：{姓名}-{学号}.{扩展名}\n- 文件[附件]：{原名}\n- 合包[作业,附件]：按方向/{方向}.zip","password":"test123"}
    form=call("forms",draft)["id"]
    base="forms/"+form
    call(base,user="other",status=404)
    call(base+"/status",user="other",status=404)
    call(base,method="DELETE",user="other",status=404)
    public=call("fill/"+form,user="")
    assert sorted(public)==["active","protected","title"]
    unlock="fill/"+form+"/unlock"
    call(unlock,{"password":"bad"},user="",status=403)
    def issue():
        return call(unlock,{"password":draft["password"]},user="")["token"]
    token=issue()
    answers={"方向":"A","标签":["X","Y"],"备注":"=1+2","描述":{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"正文","marks":[{"type":"bold"}]}]}]}}
    files=[("作业","00123_张三.pdf",b"one"),("附件","info.txt",b"note")]
    send(form,token,{**answers,"方向":"C"},files,422)
    send(form,token,answers,[],422)
    send(form,token,answers,files)
    send(form,token,answers,files,401)
    send(form,issue(),answers,files)
    send(form,issue(),answers,[("作业","unknown.pdf",b"other")])
    st=wait(base+"/status",lambda s:all(r["state"] in ("done","review") for r in s["rows"]))
    assert st["rows"][0]["state"]=="review",st
    rid=st["rows"][0]["id"]
    call("responses/"+rid,user="other",status=404)
    call(base+"/generate",{"prompt":"","expected":3,"close":True},status=422)
    call("responses/"+rid,{"values":{"学号":"00456","姓名":"李四"}},method="PATCH")
    call(base+"/generate",{"prompt":"","expected":2,"close":True},status=422)
    call(base+"/generate",{"prompt":"","expected":3,"close":True})
    st=wait(base+"/status",lambda s:s["exports"][0]["state"] in ("done","failed"))
    assert st["exports"][0]["state"]=="done" and not st["active"],st
    path="exports/"+st["exports"][0]["id"]
    call(path,user="other",status=404)
    z=call(path)
    assert b"'=1+2" in z.read("名单.csv")
    assert "**正文**" in z.read("答卷/0001.md").decode()
    xlsx=zipfile.ZipFile(io.BytesIO(z.read("名单.xlsx")))
    assert b"00123" in xlsx.read("xl/worksheets/sheet1.xml")
    nested=zipfile.ZipFile(io.BytesIO(z.read("按方向/A.zip")))
    assert nested.testzip() is None
    assert nested.read("张三-00123.pdf")==b"one"
    assert nested.read("张三-00123 (2).pdf")==b"one"
    assert nested.read("李四-00456.pdf")==b"other"
    assert len(z.read("附件清单.jsonl").splitlines())==5
    call(base,method="DELETE")
    call(path,status=404)
    draft.pop("password")
    form=call("forms",draft)["id"]
    base="forms/"+form
    assert not call("fill/"+form,user="")["protected"]
    ticket=call("fill/"+form+"/unlock",{},user="")["token"]
    call(base,{"active":True,"password":"5678"},method="PATCH")
    send(form,ticket,answers,files,401)
    call("fill/"+form+"/unlock",{},user="",status=403)
    call(base,{"active":True,"password":""},method="PATCH")
    call("fill/"+form+"/unlock",{},user="")
    call(base,method="DELETE")
    # A collector with an AI summary remains downloadable while a provider is offline.
    fixed="- 提取[文件]：学号,姓名 | 模板 {学号}_{姓名}\n- 智能汇总：班级 | 汇总分布"
    initial="- 文件：普通/{原名}\n- 表格：汇总.xlsx"
    form=call("forms",{"title":"归档","content":"- 班级 [文本]*\n- 文件 [文件]*","output":fixed+"\n"+initial})["id"]
    base="forms/"+form
    assert call(base)["layout"]==initial
    ticket=call("fill/"+form+"/unlock",{},user="")
    assert ticket["aiFields"]==["班级"]
    send(form,ticket["token"],{"班级":"一班"},[("文件","张三 00123.txt",b"example")])
    row=wait(base+"/status",lambda s:s["rows"][0]["state"]=="done")["rows"][0]
    opts={"close":False,"expected":1,"prompt":""}
    call(base+"/generate",opts,status=422)
    opts["skip_ai"]=True
    for forbidden in ["- 派生[班级]：其他 | 概述","- 智能汇总：班级 | 新要求","- 文件：../{原名}"]:
        call(base+"/generate",{**opts,"layout":forbidden},status=422)
    changed="- 合包[文件]：合集/{班级}.zip\n- 文件：{学号}-{姓名}.{扩展名}\n- 表格：成绩.csv | 姓名,学号"
    call(base+"/generate",{**opts,"layout":changed})
    st=wait(base+"/status",lambda s:s["exports"][0]["state"] in ("done","failed"))
    pack=st["exports"][0]
    assert pack["state"]=="done" and not pack["stale"] and st["active"],st
    z=call("exports/"+pack["id"])
    assert "智能汇总.txt" not in z.namelist() and b"00123" in z.read("成绩.csv")
    assert zipfile.ZipFile(io.BytesIO(z.read("合集/一班.zip"))).read("00123-张三.txt")==b"example"
    assert call(base)["output"]==fixed+"\n"+initial
    call("responses/"+row["id"],{"values":{"姓名":"李四","学号":"00123"}},method="PATCH")
    assert call(base+"/status")["exports"][0]["stale"]
    call(base+"/generate",opts)
    st=wait(base+"/status",lambda s:s["exports"][0]["state"]=="done")
    assert not st["exports"][0]["stale"]
    assert "普通/张三 00123.txt" in call("exports/"+st["exports"][0]["id"]).namelist()
    call("exports/"+pack["id"],status=404)
    call(base,method="DELETE")
    print("One-off export layout, offline fallback, immutable processing scope and stale results verified")
    draft["password"]="test123"
    print("IAM isolation, all field types, review, progress, CSV/XLSX and nested ZIP verified")
    if os.getenv("SKIP_LARGE"):
        return
    draft.update(content="- 文件上传 [文件]*",output="- 文件：{原名}")
    form=call("forms",draft)["id"]
    unlock="fill/"+form+"/unlock"
    token=issue()
    send(form,token,{},[("文件上传","big.bin",b"x"*(100*MIB+1))],413)
    send(form,token,{},[("文件上传","ok.bin",b"y"*(100*MIB))])
    st=wait("forms/"+form+"/status",lambda s:s["rows"][0]["state"]=="done")
    assert st["rows"][0]["bytes"]==100*MIB
    print("100 MiB accepted and verified, 100 MiB + 1 byte rejected")

if __name__=="__main__":
    with tempfile.TemporaryDirectory() as root:
        proc=subprocess.Popen([str(EXE)],env={**os.environ,"COLLECT_DATA":root,"COLLECT_DEV":"1","COLLECT_ORIGIN":BASE})
        try:
            for _ in range(80):
                if proc.poll() is not None:
                    raise RuntimeError("Test service failed")
                try:
                    call("health")
                    break
                except OSError:
                    time.sleep(.1)
            assert pathlib.Path(root,"collect.sqlite").is_file()
            exercise()
        finally:
            proc.terminate()
            proc.wait(timeout=5)
