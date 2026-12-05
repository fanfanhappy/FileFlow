type Props={timestamp:number;restored:boolean;cancelled:boolean;scanning:boolean};

export function SnapshotStatus({timestamp,restored,cancelled,scanning}:Props){
 const date=new Date(timestamp*1000);
 const time=Number.isFinite(timestamp)&&!Number.isNaN(date.getTime())
  ? date.toLocaleString('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false})
  : '时间未记录';
 const label=scanning?'正在重新扫描，当前显示上次结果':cancelled?'扫描未完成':restored?'历史快照':'扫描结果';
 return <span className="scan-snapshot" title="扫描列表是该时间点的快照；规则试算和新整理预览会重新读取当前目录。" role="status" aria-label="扫描快照状态" data-source={restored?'restored':'current'}>
  <strong>{label}</strong><span>{restored||scanning?'上次扫描':'本次扫描'}：{time}</span>{(restored||scanning||cancelled)&&<span>{cancelled?'结果不完整，请重新扫描':'文件可能已变化，请刷新后核对'}</span>}
 </span>;
}
