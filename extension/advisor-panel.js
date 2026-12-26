(() => {
  'use strict';
  function create({language,container}) {
    const host=document.createElement('section');host.id='godfield-move-advisor';
    const shadow=host.attachShadow({mode:'open'});
    const el=(tag,cls,text)=>{const n=document.createElement(tag);if(cls)n.className=cls;if(text!==undefined)n.textContent=text;return n;};
    const style=el('style');style.textContent=`
      :host{all:initial;display:block;width:100%;font:12px/1.5 system-ui,sans-serif;color:#183e33;color-scheme:light}
      :host([hidden]){display:none!important}*{box-sizing:border-box}[hidden]{display:none!important}button,summary{cursor:pointer}button{font:inherit}
      .shell{background:#eff8ec;overflow:hidden}
      header{display:flex;align-items:center;gap:8px;padding:8px 10px;background:#075741;color:#eeffee}h2{font-size:14px;margin:0;flex:1}
      header button{border:1px solid #81c6a6;border-radius:5px;background:transparent;color:inherit;min-width:30px;min-height:28px}
      .content{padding:10px;max-height:min(55dvh,520px);overflow:auto;overscroll-behavior:contain;scrollbar-width:thin}
      .status{margin:0 0 6px;font-size:11px;color:#426657}.best{font-size:15px;font-weight:750;margin:5px 0;overflow-wrap:anywhere}
      .search-option{display:flex;gap:6px;align-items:center;font-size:11px;margin:0 0 8px}.search-option input{margin:0}.search-option select{font:inherit;min-width:0;max-width:100%}
      .best.recommended{background:#fff0af;border-left:4px solid #d49600;border-radius:5px;padding:8px}.selection .item{border:2px solid #d49600;background:#fff9df}
      .selection{display:flex;flex-wrap:wrap;gap:6px;margin:8px 0}.item{display:flex;gap:5px;align-items:center;border:1px solid #96bea2;border-radius:6px;padding:4px;background:#fff;min-width:0;max-width:100%}
      .item img{width:32px;height:32px;object-fit:contain}.item span{overflow-wrap:anywhere}.meta{display:block;font-size:10px;color:#527566}.reason,.notice{font-size:11px;margin:6px 0}
      .notice{color:#765720;background:#fff2cf;padding:6px;border-radius:5px}.target{font-weight:700;color:#006a51;margin:6px 0}
      details{border-top:1px solid #b5d5bd;margin-top:10px;padding-top:7px}summary{font-weight:650;color:#075741}ol{padding:0;list-style:none;margin:8px 0}li{padding:8px 6px;border-top:1px solid #d0e3d2;overflow-wrap:anywhere}li.recommended{background:#d8f1c9;border-left:3px solid #008f6f}
      .candidate-title{font-weight:700}.scores{font-size:10px;color:#527566;margin-top:4px}.player{margin-top:7px}.player .items{display:flex;flex-wrap:wrap;gap:4px;margin-top:5px}.player .item{font-size:10px}.player .item img{width:24px;height:24px}
      pre{font:10px/1.4 ui-monospace,monospace;white-space:pre-wrap;overflow-wrap:anywhere;max-height:250px;overflow:auto}p{overflow-wrap:anywhere}
      button:focus-visible,summary:focus-visible,input:focus-visible,select:focus-visible{outline:3px solid #ffd567;outline-offset:-2px}
      @media(max-height:500px){.content{max-height:calc(100dvh - 250px)}}
    `;
    const shell=el('div','shell'),header=el('header'),title=el('h2','','Move advisor');
    const toggle=el('button','','−');toggle.setAttribute('aria-label','Collapse move advisor');toggle.setAttribute('aria-expanded','true');
    header.append(title,toggle);const content=el('div','content');content.id='advisor-content';toggle.setAttribute('aria-controls',content.id);
    const status=el('p','status'),best=el('p','best'),selection=el('div','selection'),target=el('p','target'),reason=el('p','reason'),notice=el('p','notice');
    const searchOption=el('label','search-option'),expandedSearch=el('input');expandedSearch.type='checkbox';
    searchOption.append(expandedSearch,el('span','','Explore more moves (experimental, slower)'));
    try{expandedSearch.checked=localStorage.getItem('godfield-advisor-expanded-v1')==='true';}catch{}
    const modelOption=el('label','search-option'),advisorModel=el('select');
    advisorModel.setAttribute('aria-label','Advisor model');
    modelOption.append(el('span','','Advisor model'),advisorModel);
    for(const [value,label] of [['original','Learned policy (default)'],['fullinfo','Retrained (experimental)']]){
      const option=el('option','',label);option.value=value;advisorModel.append(option);
    }
    try{if(localStorage.getItem('godfield-advisor-model-v1')==='fullinfo')advisorModel.value='fullinfo';}catch{}
    status.setAttribute('role','status');best.setAttribute('aria-live','polite');
    const analysis=el('details','analysis'),summary=el('summary','','Alternatives & full information');
    const explanation=el('p','reason'),candidates=el('ol','candidates'),info=el('div','full-info');
    const raw=el('details'),rawSummary=el('summary','','Decision input (local, sanitized)'),rawText=el('pre');raw.append(rawSummary,rawText);
    analysis.append(summary,explanation,candidates,info,raw);
    content.append(modelOption,searchOption,status,best,selection,target,reason,notice,analysis);shell.append(header,content);shadow.append(style,shell);container.append(host);
    let collapsed=false,state={players:[]},result=null,elapsed=0,key=null,job=null,connection=null,epoch=0,lastVersion=null,lastStamp=null,prepared=null,problem='Waiting for a live game.';
    const highlights=GodfieldAdvisorHighlights.create();
    expandedSearch.onchange=()=>{try{localStorage.setItem('godfield-advisor-expanded-v1',String(expandedSearch.checked));}catch{}key=null;update(state);};
    advisorModel.onchange=()=>{try{localStorage.setItem('godfield-advisor-model-v1',advisorModel.value);}catch{}key=null;update(state);};
    toggle.onclick=()=>{collapsed=!collapsed;content.hidden=collapsed;toggle.textContent=collapsed?'+':'−';toggle.setAttribute('aria-expanded',String(!collapsed));toggle.setAttribute('aria-label',`${collapsed?'Expand':'Collapse'} move advisor`);};
    const model=id=>GodfieldLocalization.item(id,language());
    const itemName=id=>model(id)?.name||`Item #${id}`;
    function card(item,order=null){
      const row=el('div','item'),name=el('span','',`${order===null?'':`${order}. `}${itemName(item.modelId)}`);
      row.setAttribute('role','group');row.setAttribute('aria-label',itemName(item.modelId));
      const image=model(item.modelId)?.image;
      if(image){const img=el('img');img.alt='';img.src=image;img.referrerPolicy='no-referrer';img.onerror=()=>img.remove();row.append(img);}
      name.append(el('small','meta',`Card ${item.id} · model #${item.modelId}${item.used?' · performed':''}`));
      if(item.fakeModelId>0&&item.fakeModelId!==item.modelId)name.append(el('small','meta',`Dream appearance: ${itemName(item.fakeModelId)}`));
      row.append(name);return row;
    }
    function selected(command,actor){return (command.itemIds||[]).map(id=>id===0?{id:0,modelId:state.decision.tiebreakGF!==null&&state.decision.gf>=state.decision.tiebreakGF?2:1}:actor.items.find(i=>i.id===id)).filter(Boolean);}
    function moveLabel(command,actor){
      if(typeof command.bought==='boolean')return `${command.bought?'Buy':'Decline'} ${itemName(state.decision.attacks[0].buyingItemModelId)}`;
      const items=selected(command,actor);
      if(!items.length)return result?.phase==='defense'?'Take the hit / use no items':'Pray';
      return items.map(i=>itemName(i.modelId)).join(' → ');
    }
    function targetLabel(command){
      const p=state.players.find(p=>p.id===command.targetPlayerId);
      let text=p?`Target: ${p.name} (player ${p.id})`:'';
      if(Number.isSafeInteger(command.mp)&&Number.isSafeInteger(command.cp)){
        const actor=state.players.find(p=>p.id===result.actorId);
        text+=(text?' · ':'')+`Exchange to HP ${actor.hp+actor.mp+actor.cp-command.mp-command.cp}, MP ${command.mp}, money ${command.cp}`;
      }
      return text;
    }
    function draw(){
      content.lang=language();
      highlights.update(state,result);
      best.classList.toggle('recommended',Boolean(result));
      selection.replaceChildren();candidates.replaceChildren();info.replaceChildren();target.textContent='';reason.textContent='';notice.hidden=true;
      analysis.hidden=!result;
      if(!result){status.textContent=prepared?`Player ${prepared.actorId} · ${prepared.phase} · update ${state.updateCount}`:'Full-information analysis · local to this tab';best.textContent=problem;title.textContent='Move advisor';return;}
      const actor=state.players.find(p=>p.id===result.actorId);if(!actor)return;
      const label=moveLabel(result.command,actor);
      status.textContent=`${actor.name} · ${result.phase==='defense'?'Defense':result.phase==='buy'?'Purchase':'Turn'} · update ${state.updateCount}`;
      best.textContent=`Best move: ${label}`;title.textContent=collapsed?`${actor.name}: ${label}`:'Move advisor';
      selected(result.command,actor).forEach((item,i)=>selection.append(card(item,i+1)));
      target.textContent=targetLabel(result.command);
      const chosen=result.candidates[result.chosen];
      reason.textContent=`${result.method==='search'?'Full-information search':result.method==='policy'?'Learned policy fallback':'Heuristic fallback'} · ${result.candidates.length} candidates · ${Math.round(elapsed)} ms`;
      if(chosen.value!==null)reason.textContent+=` · model value ${(chosen.value*100).toFixed(1)}%`;
      const notes=[];
      if(result.model==='fullinfo')notes.push('Retrained on full-information self-play with a retuned policy. Experimental: stronger play is not established.');
      if(result.model==='fullinfo'&&result.policy==='ffa')notes.push('Free-for-all scored below parity in earlier tests.');
      if(result.expandedSearch)notes.push('Experimental broader search; benchmarks have not established stronger play.');
      if(result.method!=='search')notes.push('The engine could not simulate its leading option. Showing the bot’s first choice.');
      if(actor.curses.includes('fog'))notes.push('Fog is active: the server may randomize the target.');
      if(notes.length){notice.hidden=false;notice.textContent=notes.join(' ');}
      explanation.textContent=`${result.screened?`Screened ${result.screened} moves against the actual hands, keeping the original shortlist and adding promising alternatives. Added moves must beat the standard recommendation by more than ${(result.extraMargin*100).toFixed(0)} model-value points. `:''}Compared ${result.candidates.length} finalists with ${result.worlds} simulations each. All received hands, teams, curses, guardians and pending attacks are included; Dream uses real item IDs. Future draws and random effects are sampled. Model values are estimates, not guaranteed win rates. ${result.model==='fullinfo'?'The heuristic ranks the moves.':'The learned policy shortlists moves using public information and the acting hand.'} Search keeps the first choice unless another move improves its value by more than ${(result.margin*100).toFixed(0)} points. Unsupported future mechanics can shorten a rollout.`;
      const ordered=[...result.candidates].sort((a,b)=>Number(b.recommended)-Number(a.recommended)||(b.value??-1)-(a.value??-1)||b.heuristic-a.heuristic);
      for(const c of ordered){const li=el('li',c.recommended?'recommended':'');li.append(el('div','candidate-title',`${c.recommended?'★ ':''}${moveLabel(c.command,actor)}`));const t=targetLabel(c.command);if(t)li.append(el('div','',t));li.append(el('div','scores',`Model value: ${c.value===null?'unavailable':`${(c.value*100).toFixed(1)}%`} · heuristic score ${c.heuristic.toFixed(2)} · ${c.samples}/${result.worlds} simulations · ${c.source==='revealed-hands'?'Revealed-hand screening':c.source==='learned'?'Learned shortlist':'Heuristic shortlist'}`));candidates.append(li);}
      info.append(el('p','reason',`Full information used · GF ${state.decision.gf} · Apocalypse ${state.decision.tiebreakGF??'off'} · ${state.decision.attacks.length} queued attacks`));
      for(const p of state.players){
        const d=el('details','player');d.append(el('summary','',`${p.name} · player ${p.id}${p.dead?' · eliminated':''}`));
        d.append(el('p','reason',`HP ${p.hp} · MP ${p.mp} · money ${p.cp} · ${p.team?`team ${p.team}`:'solo'} · curses: ${p.curses.join(', ')||'none'} · guardian: ${p.guardian||'none'} · confusion: ${p.confusionCount}`));
        const items=el('div','items');for(const item of p.items){if(item.id===0&&item.modelId===0)items.append(el('span','meta','Pending refill'));else items.append(card(item));}d.append(items);info.append(d);
      }
      rawText.textContent=JSON.stringify(prepared.position,null,2);
    }
    const engine=GodfieldAdvisor.createEngine((id,value,ms)=>{
      if(id!==job)return;
      if(value.error){result=null;problem=`No recommendation: ${value.error}`;}
      else{result=value;elapsed=ms;problem='';}
      draw();
    });
    function update(next){
      const previousStatus=state.status;
      state=next;
      if(connection!==next.connectionId){connection=next.connectionId;lastVersion=lastStamp=null;epoch++;key=null;engine.clear();}
      if(['lobby','left','missing'].includes(next.status))lastVersion=lastStamp=null;
      // A new game is allowed to restart its version counter. An unexplained
      // regression is stale. Cached or pending versions cannot advance the
      // confirmed baseline, and a replayed old opening is not a new game.
      const confirmed=!next.fromCache&&!next.pendingWrites;
      const stamp=next.observation?.stamp;
      const newGame=next.observation?.startsGame&&(previousStatus==='finished'||
        Number.isFinite(stamp)&&Number.isFinite(lastStamp)&&stamp>lastStamp);
      const oldVersion=confirmed&&Number.isSafeInteger(lastVersion)&&next.updateCount<lastVersion&&!newGame;
      if(confirmed&&!oldVersion&&Number.isSafeInteger(next.updateCount)){
        lastVersion=next.updateCount;if(Number.isFinite(stamp))lastStamp=stamp;
      }
      prepared=oldVersion?{error:'An older snapshot arrived; waiting for the current state.'}:GodfieldAdvisor.prepare(next);
      if(prepared.error){problem=prepared.error;prepared=null;result=null;key=null;job=null;engine.clear();draw();return;}
      prepared.position.expandedSearch=expandedSearch.checked;
      prepared.position.advisorModel=advisorModel.value;
      const nextKey=JSON.stringify([epoch,prepared.position]);
      if(nextKey!==key){key=nextKey;result=null;problem='Evaluating best move…';job=engine.analyze(prepared.position);}
      draw();
    }
    draw();
    return Object.freeze({update});
  }
  globalThis.GodfieldAdvisorPanel=Object.freeze({create});
})();
