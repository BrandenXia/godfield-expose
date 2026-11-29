(() => {
  'use strict';
  // Pure helpers are also used by the offline regression tests. Unknown or
  // partial states never silently become an ordinary attack-turn suggestion.
  function prepare(state) {
    if (state.status !== 'playing') return {error: state.status === 'finished' ? 'Game finished.' : 'Waiting for a live game.'};
    if (state.fromCache || state.pendingWrites) return {error:'Waiting for a confirmed live snapshot.'};
    if (!state.decision?.complete || !Number.isSafeInteger(state.updateCount)) return {error:'Waiting for complete turn information.'};
    const {players, decision} = state;
    if (!Array.isArray(players) || players.length < 2 || players.length > 9 ||
        !Array.isArray(decision.attacks) || decision.attacks.length > 64) return {error:'Unsupported game state.'};
    if (players.some(p => !p?.itemsAvailable || p.itemsTruncated || !Array.isArray(p.items) || p.items.length > 64)) {
      return {error:'Full inventories are not available; no move inferred.'};
    }
    const first = decision.attacks[0];
    const actorId = first ? first.buyingItemModelId > 0 ? first.playerId : first.targetPlayerId : decision.attackTurnPlayerId;
    const actor = players.find(p => p.id === actorId);
    if (!actor || actor.dead) return {error:'Waiting for the next decision.'};
    if (!first && actor.confusionCount > 0) return {error:`${actor.name}: Confusion lets the server choose the turn.`};
    const position = {players:players.map(p => ({id:p.id, hp:p.hp, mp:p.mp, cp:p.cp, team:p.team,
      dead:p.dead, curses:p.curses, guardian:p.guardian, confusionCount:p.confusionCount,
      itemsAvailable:p.itemsAvailable, itemsTruncated:p.itemsTruncated,
      items:p.items.map(i=>({id:i.id,modelId:i.modelId,used:i.used}))})), decision, updateCount:state.updateCount};
    return {position, actorId, phase:first ? first.buyingItemModelId > 0 ? 'buy' : 'defense' : 'turn'};
  }

  // Runs in a dedicated worker: no DOM, game bridge, network, or submit path.
  function workerMain() {
    let wasm;
    const encoder = new TextEncoder(), decoder = new TextDecoder();
    function call(value) {
      const bytes = encoder.encode(JSON.stringify(value));
      const ptr = wasm.alloc(bytes.length);
      try {
        new Uint8Array(wasm.memory.buffer,ptr,bytes.length).set(bytes);
        const len = wasm.run(ptr,bytes.length);
        return JSON.parse(decoder.decode(new Uint8Array(wasm.memory.buffer,wasm.output_ptr(),len)));
      } finally { wasm.dealloc(ptr,bytes.length); }
    }
    self.onmessage = async ({data}) => {
      try {
        if (data.type === 'init') {
          const {instance} = await WebAssembly.instantiate(data.bytes,{});
          wasm = instance.exports;
          const result = call({op:'init',catalog:data.catalog});
          if (result.error) throw new Error(result.error);
          self.postMessage({type:'ready'});
        } else if (data.type === 'analyze') {
          const start = performance.now();
          const result = call({state:data.state});
          self.postMessage({type:'result',id:data.id,result,elapsed:performance.now()-start});
        }
      } catch (error) { self.postMessage({type:'error',id:data.id,error:String(error.message || error)}); }
    };
  }

  function createEngine(onResult) {
    let worker = null, ready = false, pending = null, active = null, timeout = null, sequence = 0;
    function stop() { clearTimeout(timeout); if(worker){worker.onmessage=worker.onerror=null;worker.terminate();} worker=null; ready=false; active=null; }
    function fail(message) { const job = pending || active; pending=null; stop(); if(job)onResult(job.id,{error:message}); }
    function send() {
      if (!ready || active || !pending) return;
      active=pending;pending=null;
      worker.postMessage({type:'analyze',id:active.id,state:active.state});
      timeout=setTimeout(()=>fail('Analysis timed out. Try the next update or reload.'),15000);
    }
    function start() {
      try {
        const url = URL.createObjectURL(new Blob([`(${workerMain.toString()})()`],{type:'text/javascript'}));
        try { worker = new Worker(url); } finally { URL.revokeObjectURL(url); }
        worker.onerror = event => { event.preventDefault(); fail('The browser could not run the local bot engine.'); };
        worker.onmessage = ({data}) => {
          if(data.type==='ready'){clearTimeout(timeout);ready=true;send();return;}
          if(data.type==='error'){fail(data.error);return;}
          if(data.type==='result' && active?.id===data.id){
            clearTimeout(timeout);active=null;
            if(!pending)onResult(data.id,data.result,data.elapsed);
            send();
          }
        };
        const bytes=Uint8Array.from(atob(GODFIELD_BOT_ENGINE.base64),c=>c.charCodeAt(0));
        const catalog=GODFIELD_CATALOG.models.map((m,i)=>({...m,name:GODFIELD_CATALOG.languages.en.names[i]}));
        worker.postMessage({type:'init',bytes,catalog},[bytes.buffer]);
        timeout=setTimeout(()=>fail('The local bot engine did not start.'),15000);
      } catch { fail('This browser does not support the local bot engine.'); }
    }
    return {
      analyze(state){const id=++sequence;pending={id,state};queueMicrotask(()=>{if(pending){if(!worker)start();else send();}});return id;},
      clear(){pending=null;stop();},
    };
  }
  const api=Object.freeze({prepare,createEngine});
  if(typeof module!=='undefined'&&module.exports)module.exports=api;
  else globalThis.GodfieldAdvisor=api;
})();
