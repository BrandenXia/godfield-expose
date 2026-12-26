(() => {
  'use strict';
  const integer = value => Number.isSafeInteger(value) ? value : null;
  const label = (value, fallback = '') => typeof value === 'string' ? value.slice(0, 120) : fallback;
  // This is intentionally an exact schema adapter, not a recursive search for
  // anything named "items" (events also contain items, and aren't inventories).
  function normalizeRoom(data) {
    if (!data || typeof data !== 'object') {
      return { status: 'unsupported', players: [] };
    }
    // Empty live lobbies omit `game`; users identifies the room document.
    if (data.game === null || (data.game === undefined && Array.isArray(data.users))) {
      return { status: 'lobby', players: [] };
    }
    if (!Array.isArray(data.game?.players)) return { status: 'unsupported', players: [] };
    const players = data.game.players.slice(0, 9).map((player, index) => {
      player = player && typeof player === 'object' ? player : {};
      return {
        id: integer(player.id) ?? index,
        name: label(player.name, `Player ${index + 1}`),
        alias: label(player.alias),
        // The native client defaults absent/null teams to solo (0), including
        // duels. Keep malformed explicit values unknown instead of inventing allies.
        team: player.team == null ? 0 : Number.isSafeInteger(player.team) && player.team >= 0 && player.team <= 4 ? player.team : null,
        curses: Array.isArray(player.curses) ? player.curses.filter(curse =>
          ['cold', 'fever', 'hell', 'heaven', 'fog', 'flash', 'dream', 'darkcloud'].includes(curse)).slice(0, 8) : [],
        hp: integer(player.hp), mp: integer(player.mp), cp: integer(player.cp),
        dead: player.dead === true,
        guardian: typeof player.guardian === 'string' ? label(player.guardian) : null,
        confusionCount: player.confusionCount === undefined ? 0 : integer(player.confusionCount),
        itemsAvailable: Array.isArray(player.items),
        itemsTruncated: Array.isArray(player.items) && player.items.length > 64,
        items: Array.isArray(player.items) ? player.items.slice(0, 64).map(item => ({
          id: integer(item?.id),
          modelId: integer(item?.modelId),
          fakeModelId: integer(item?.fakeModelId),
          used: item?.used === true
        })) : []
      };
    });
    return {
      status: data.game.isOver === true ? 'finished' : 'playing',
      updateCount: integer(data.game.updateCount),
      // Public decision fields only. Keep the entire bounded queue so the bot
      // does not evaluate a defense as though later attacks had disappeared.
      decision: {
        complete: data.game.players.length <= 9 && Number.isSafeInteger(data.game.gf) &&
          Number.isSafeInteger(data.game.attackTurnPlayerId) &&
          (data.game.tiebreakGF == null || Number.isSafeInteger(data.game.tiebreakGF)) &&
          data.game.players.every(p => p && (p.guardian == null || typeof p.guardian === 'string')) &&
          (data.game.attacks === undefined || Array.isArray(data.game.attacks) && data.game.attacks.length <= 64),
        gf: integer(data.game.gf),
        tiebreakGF: data.game.tiebreakGF === undefined ? null : integer(data.game.tiebreakGF),
        attackTurnPlayerId: integer(data.game.attackTurnPlayerId),
        // Guardian attacks resume a turn whose end-of-turn effects already ran.
        guarded: Array.isArray(data.game.events) && data.game.events.some(e => e?.action === 'attackByGuardian'),
        attacks: Array.isArray(data.game.attacks) ? data.game.attacks.slice(0, 64).map(attack => ({
          playerId: integer(attack?.playerId), targetPlayerId: integer(attack?.targetPlayerId),
          itemModelIds: Array.isArray(attack?.itemModelIds) && attack.itemModelIds.length <= 64
            ? attack.itemModelIds.map(integer) : [],
          atk: attack?.atk === undefined ? 0 : integer(attack.atk),
          cp: attack?.cp === undefined ? 0 : integer(attack.cp),
          mp: attack?.mp === undefined ? 0 : integer(attack.mp),
          hitRate: attack?.hitRate === undefined ? 0 : integer(attack.hitRate),
          reversed: attack?.reversed === true,
          guardian: typeof attack?.guardian === 'string' ? label(attack.guardian) : null,
          buyingItemModelId: attack?.buyingItemModelId === undefined ? 0 : integer(attack.buyingItemModelId)
        })) : []
      },
      observation: {
        eventsAvailable: Array.isArray(data.game.events),
        truncated: Array.isArray(data.game.events) && data.game.events.length > 256,
        startsGame: Array.isArray(data.game.events) && data.game.events.slice(0, 256).some(e => e?.action === 'startGame'),
        gifts: Array.isArray(data.game.events) ? data.game.events.slice(0, 256).filter(e => e?.action === 'gift').map(e => integer(e.item?.modelId)) : [],
        // A public update timestamp helps distinguish a new version-1 game from
        // a replay of the previous opening. No room or account ID crosses here.
        stamp: Number.isSafeInteger(data.game.updatedAt?.seconds) && Number.isSafeInteger(data.game.updatedAt?.nanoseconds)
          ? data.game.updatedAt.seconds * 1000 + data.game.updatedAt.nanoseconds / 1e6 : null
      },
      players
    };
  }
  const api = Object.freeze({ normalizeRoom });
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else Object.defineProperty(window, '__godfieldInspectorSchema', { value: api, configurable: true });
})();
