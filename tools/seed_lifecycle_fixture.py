"""Only creates aging scenarios inside the native-lifecycle test's owned database."""
import argparse,json,sqlite3,time
from pathlib import Path
p=argparse.ArgumentParser();p.add_argument('data');p.add_argument('--automatic',action='store_true');args=p.parse_args()
data=Path(args.data).resolve()
assert data.name=='data' and data.parent.name.startswith('native-lifecycle-') and data.parent.parent.name=='work'
c=sqlite3.connect(data/'fileflow.db')
assert c.execute('PRAGMA user_version').fetchone()[0]==10
now=int(time.time());old=now-200*86400
base=json.loads(c.execute("SELECT payload FROM batches ORDER BY created DESC LIMIT 1").fetchone()[0])
def batch(id,status,scan,created):
    b={**base,'id':id,'status':status,'scanId':scan,'createdAt':created,'expiresAt':created+900}
    c.execute('INSERT INTO batches VALUES(?,?,?,?)',(id,json.dumps(b,ensure_ascii=False),status,created))
    c.execute("UPDATE record_meta SET changed=? WHERE kind='batches' AND id=?",(created,id))
def snapshot(id,created):
    original=json.loads(c.execute('SELECT payload FROM scans LIMIT 1').fetchone()[0]);s={**original,'id':id,'timestamp':created}
    c.execute('INSERT INTO scans VALUES(?,?,?,?)',(id,s['rootId'],json.dumps(s,ensure_ascii=False),created))
    c.execute("UPDATE record_meta SET purpose='full',scope='regular' WHERE kind='scans' AND id=?",(id,))
if args.automatic:
    snapshot('auto-cache',old);batch('auto-terminal','discarded','auto-cache',old)
    c.execute("DELETE FROM settings WHERE key='maintenance.last-evaluation'")
else:
    for i in range(12):snapshot(f'cache-scan-{i}',old+i)
    batch('old-terminal','discarded','cache-scan-0',old)
    for i in range(230):batch(f'history-{i:04}','completed','protected-history-scan',now-1000-i)
    batch('older-exception','preview','protected-exception-scan',old)
    operation=json.loads(c.execute('SELECT payload FROM operations LIMIT 1').fetchone()[0])
    operation={**operation,'id':'older-blocked-operation','state':'blocked','reasons':['历史权限不足']}
    c.execute("INSERT INTO operations VALUES(?,?,0,'blocked',?,NULL,NULL,'历史权限不足')",('older-blocked-operation','older-exception',json.dumps(operation,ensure_ascii=False)))
    for i in range(620):
        r={'id':f'old-observation-{i:04}','monitorId':'historical-monitor','createdAt':old+i,'firstAt':old+i,'lastAt':old+i,'observations':1,'status':'observing','message':'历史普通观察','stableFiles':0,'batchId':None,'rootName':'隔离样本','rootPath':'owned','profileName':'默认方案'}
        c.execute('INSERT INTO folder_runs VALUES(?,?,?,?)',(r['id'],r['monitorId'],r['createdAt'],json.dumps(r,ensure_ascii=False)))
        c.execute("UPDATE record_meta SET changed=? WHERE kind='folder_runs' AND id=?",(old+i,r['id']))
    r={**r,'id':'important-error','status':'error','message':'保留的重要错误'}
    c.execute('INSERT INTO folder_runs VALUES(?,?,?,?)',(r['id'],r['monitorId'],old,json.dumps(r,ensure_ascii=False)))
    c.execute("INSERT INTO folder_outputs VALUES('owned-suppression','signature')")
c.commit();c.close()
print(json.dumps({'ownedData':str(data),'automatic':args.automatic},ensure_ascii=True))
