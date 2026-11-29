(() => {
  'use strict';
  const CHANNEL='godfield-room-inspector-v1';
  function create() {
    const style=document.createElement('style');
    style.textContent=`
      #main [data-gfi-advisor-highlight] { outline:3px solid #ffce32!important; outline-offset:-3px!important; }
      #main [data-gfi-advisor-highlight="target"] { outline-color:#00dfc4!important; }
      #main [data-gfi-advisor-highlight]::after { content:attr(data-gfi-advisor-label); position:absolute; top:3px; right:3px; z-index:100; padding:2px 5px; border-radius:4px; background:#ffce32; color:#183e33; font:bold 12px/1.4 system-ui,sans-serif; pointer-events:none; }
      #main [data-gfi-advisor-highlight="target"]::after { display:none; }
    `;
    document.documentElement.append(style);
    const marked=new Set();
    let state=null,result=null,request=0,frame=0;
    function remove(node){
      node.removeAttribute('data-gfi-advisor-highlight');node.removeAttribute('data-gfi-advisor-label');marked.delete(node);
    }
    function clear(){for(const node of marked)remove(node);}
    function schedule(){
      if(frame||!result)return;
      frame=requestAnimationFrame(()=>{
        frame=0;
        if(result)window.postMessage({channel:CHANNEL,type:'list-advisor-targets',request:++request},location.origin);
      });
    }
    window.addEventListener('message',event=>{
      const data=event.data;
      if(event.source!==window||event.origin!==location.origin||data?.channel!==CHANNEL||data.type!=='advisor-targets'||
          data.request!==request||!result||!Array.isArray(data.targets)||data.targets.length>128)return;
      const actor=state.players.find(p=>p.id===result.actorId),seen=new Set();
      if(!actor){clear();return;}
      for(const target of data.targets){
        if(!target||!/^\d{1,9}$/.test(target.target))continue;
        const node=document.querySelector(`#main [data-gfi-target="${target.target}"]`);
        if(!node)continue;
        let kind,label;
        if(target.kind==='item'&&target.item){
          const item=target.item,order=result.command.itemIds?.indexOf(item.id)??-1;
          // Native cards do not carry an owner. Only mark an exact, unique
          // inventory match; shared IDs/models and virtual cards stay in the panel.
          const owners=state.players.filter(p=>p.items.some(i=>i.id===item.id&&i.modelId===item.modelId));
          if(item.id<=0||order<0||owners.length!==1||owners[0].id!==actor.id)continue;
          kind='card';label=`${order+1} · Best`;
        }else if(target.kind==='player'&&target.playerId===result.command.targetPlayerId&&
            state.players.some(p=>p.id===target.playerId&&p.name===target.name)){
          kind='target';label='Best target';
        }else continue;
        node.setAttribute('data-gfi-advisor-highlight',kind);
        node.setAttribute('data-gfi-advisor-label',label);
        seen.add(node);marked.add(node);
      }
      for(const node of marked)if(!seen.has(node))remove(node);
    });
    // Native nodes can be replaced or reordered after a room snapshot arrives.
    // Our marker attributes are excluded so painting cannot trigger a loop.
    new MutationObserver(schedule).observe(document.documentElement,
      {childList:true,subtree:true,attributes:true,attributeFilter:['data-gfi-target']});
    return Object.freeze({update(next,value){
      request++;state=next;result=value;clear();schedule();
    }});
  }
  globalThis.GodfieldAdvisorHighlights=Object.freeze({create});
})();
