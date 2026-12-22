type Props={timestamp:number;restored:boolean;cancelled:boolean;scanning:boolean;refreshState?:'idle'|'cancelled'|'failed'};

export function SnapshotStatus({timestamp,restored,cancelled,scanning,refreshState='idle'}:Props){
 const date=new Date(timestamp*1000);
 const time=Number.isFinite(timestamp)&&!Number.isNaN(date.getTime())
  ? date.toLocaleString('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hour12:false})
  : '时间未记录';
 const label=scanning?'重新扫描中':cancelled?'扫描未完成':restored?'历史快照':'扫描结果';
 return <span className="scan-snapshot" title="扫描列表为当前时间点快照；试算与预览会实时读取目录。" role="status" aria-label="扫描快照状态" data-source={restored?'restored':'current'}>
  <strong>{label}</strong><span>{restored||scanning?'上次扫描':'本次扫描'}：{time}</span>{(restored||scanning||cancelled)&&<span>{cancelled?'结果不完整':'文件可能已变化'}</span>}
 {!scanning&&refreshState!=='idle'&&<span>{refreshState==='cancelled'?'本次扫描已取消':'本次刷新失败'} · 保留上次结果</span>}</span>;
}
