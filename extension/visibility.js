(() => {
  'use strict';
  // This adapter changes the current client's view objects only. Room snapshots,
  // curse records, item instance IDs, and command submission remain untouched.
  const own = (object, key) => object && Object.getOwnPropertyDescriptor(object, key)?.value;
  const node = value => value instanceof Element;
  const itemPrototypes = new WeakSet(), playerPrototypes = new WeakSet();
  // Dart minification can rename methods without changing the view fields.
  // Item initialization still needs an explicit, verified method layout.
  const itemLayouts = [
    {init:'ho', methods:['ho','gL','bH','dj']}, // November 28 client
    {init:'hm', methods:['hm','gL','bH','dj']}, // November 12 client
    {init:'hn', methods:['hn','gL','bH','dk']}  // October 2026 client
  ];
  const fogMasks = ['el', 'em'];
  function methods(prototype, names) {
    return prototype && names.every(name => typeof own(prototype, name) === 'function');
  }
  function replace(prototype, name, wrapper) {
    const descriptor = Object.getOwnPropertyDescriptor(prototype, name);
    Object.defineProperty(prototype, name, {...descriptor, value:wrapper(descriptor.value)});
  }
  function playerLayout(view, prototype) {
    // Fog does not call status initialization or target-selection methods.
    // Requiring their minified names disabled fog whenever those names changed.
    // Instead validate the actual native hierarchy and the two fog operations.
    const root=own(view,'a'), container=own(own(view,'y'),'a');
    const status=own(own(view,'z'),'a'), plate=own(own(view,'Q'),'a');
    const button=own(own(view,'dy'),'a');
    if(!node(root)||!node(container)||!node(status)||!node(plate)||!node(button)||
        root.style.width!=='390px'||root.style.height!=='40px'||
        !Number.isSafeInteger(own(view,'c'))||typeof own(view,'e')!=='string'||
        !root.contains(container)||!status.contains(plate))return null;
    const masks=fogMasks.filter(mask=>methods(prototype,[mask,'aI']));
    return masks.length===1?{mask:masks[0]}:null;
  }
  function revealItem(view) {
    const real = own(view, 'e'), fake = own(view, 'f'), root = own(view, 'a');
    const disguise = own(own(view, 'r'), 'a');
    const category = own(own(real, 'd'), 'c'), imageName = own(real, 'c');
    if (!fake || !node(root) || !node(disguise) || !root.contains(disguise) ||
        !Number.isSafeInteger(own(real, 'a')) || own(real, 'a') <= 0 ||
        !['trade','weapons','armor','sundries','miracles','devils','guardians','phenomena'].includes(category) ||
        typeof imageName !== 'string' || !/^[a-z0-9-]+$/.test(imageName)) return;
    const art = document.createElement('div');
    art.dataset.gfiRealArt = String(real.a);
    Object.assign(art.style, {position:'absolute',left:'0',top:'0',width:'80px',height:'80px',pointerEvents:'none'});
    const fallback = document.createElement('span');
    fallback.textContent = typeof own(real, 'b') === 'string' ? real.b : `Item #${real.a}`;
    Object.assign(fallback.style, {display:'grid',placeItems:'center',width:'80px',height:'80px',fontSize:'12px',textAlign:'center',overflowWrap:'anywhere',color:'#17604e',background:'#eeffee'});
    const image = document.createElement('img');
    image.alt = fallback.textContent;
    image.width = image.height = 80;
    image.referrerPolicy = 'no-referrer';
    Object.assign(image.style, {position:'absolute',left:'0',top:'0',width:'80px',height:'80px'});
    image.onload = () => { fallback.style.display = 'none'; };
    image.onerror = () => { image.hidden = true; fallback.style.display = 'grid'; };
    image.src = `https://godfield.net/images/items/${category}/${encodeURIComponent(imageName)}.webp`;
    art.append(fallback, image);
    root.querySelectorAll('[data-gfi-real-art]').forEach(old => old.remove());
    root.insertBefore(art, root.firstChild);
    disguise.remove();
    // gL() now uses the real model for native stats, details and item selection.
    // Clearing r also prevents the game from animating a removed disguise later.
    view.f = view.r = null;
    root.dataset.gfiRevealed = 'true';
    try { view.bH(); } catch { /* Native initialization will refresh stats again. */ }
  }
  function revealPlayer(view, original) {
    const button = own(own(view, 'dy'), 'a');
    const hadTarget = node(button) && button.parentNode !== null;
    const result = Reflect.apply(original, view, [false]);
    const plate = own(own(view, 'Q'), 'a');
    if (hadTarget && node(plate) && !own(view, 'a').contains(button)) plate.append(button);
    own(view, 'a').dataset.gfiFogVisible = 'true';
    return result;
  }
  function observe(view, kind) {
    try {
      const prototype = Object.getPrototypeOf(view);
      const itemLayout = kind === 'item' && itemLayouts.find(layout => methods(prototype, layout.methods));
      if (itemLayout) {
        if (!itemPrototypes.has(prototype)) {
          replace(prototype, itemLayout.init, original => function (...args) {
            const result = Reflect.apply(original, this, args);
            try { revealItem(this); } catch { /* Preserve native initialization. */ }
            return result;
          });
          itemPrototypes.add(prototype);
        }
        // The first registration occurs during initialization; finish it first.
        queueMicrotask(() => { try { revealItem(view); } catch {} });
      }
      const fogLayout = kind === 'player' && playerLayout(view,prototype);
      if (fogLayout) {
        if (!playerPrototypes.has(prototype)) {
          replace(prototype, fogLayout.mask, original => function () { return revealPlayer(this, original); });
          // Keep the native Dart Future and animation lifecycle, always revealing.
          replace(prototype, 'aI', original => function () { return Reflect.apply(original, this, [false]); });
          playerPrototypes.add(prototype);
        }
        queueMicrotask(() => { try { if (own(view, 'CW')) view[fogLayout.mask](false); } catch {} });
      }
    } catch { /* Unknown client shapes leave the native UI intact. */ }
  }
  function style() {
    const sheet = document.createElement('style');
    sheet.id = 'godfield-visibility-style';
    sheet.textContent = '#main img[src$="images/screens/fog.webp"] { visibility: hidden !important; pointer-events: none !important; }';
    document.documentElement.append(sheet);
  }
  if (document.documentElement) style();
  else document.addEventListener('DOMContentLoaded', style, {once:true});
  globalThis.GodfieldVisibility = Object.freeze({observe});
})();
