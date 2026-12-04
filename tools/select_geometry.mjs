// Test-only access to Chromium's real picker, including its clipped scroll box.
// Option rectangles alone include off-screen rows and cannot detect overflow.
export async function openPickerMetrics(page){
 const client=await page.context().newCDPSession(page);
 try{
  const selected=await client.send('Runtime.evaluate',{expression:'document.querySelector("select:open")'});
  if(!selected.result.objectId)throw Error('No select picker is open');
  const {node}=await client.send('DOM.describeNode',{objectId:selected.result.objectId,depth:2,pierce:true});
  const picker=node.shadowRoots?.flatMap(root=>root.children||[]).find(child=>child.attributes?.includes('picker(select)'));
  if(!picker)throw Error('Runtime does not expose a bounded base-select picker');
  const {object}=await client.send('DOM.resolveNode',{backendNodeId:picker.backendNodeId});
  const {result}=await client.send('Runtime.callFunctionOn',{objectId:object.objectId,returnByValue:true,functionDeclaration:`function(){return {rect:this.getBoundingClientRect().toJSON(),scrollTop:this.scrollTop,scrollHeight:this.scrollHeight,clientHeight:this.clientHeight,scrollWidth:this.scrollWidth,clientWidth:this.clientWidth};}`});
  return result.value;
 }finally{await client.detach();}
}
