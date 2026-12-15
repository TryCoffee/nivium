// For testing/kit/youtube.sh: writes into the title what ads the player was given (placements, slots,
// player ads; "-": none), whether one is showing, and how far the video is.
setInterval(()=>{const p=document.querySelector('#movie_player'),r=p?.getPlayerResponse?.()??window.ytInitialPlayerResponse,v=document.querySelector('video');
const n=x=>x===undefined?'-':Array.isArray(x)?x.length:'?';
document.title=`PL ${n(r?.adPlacements)} SL ${n(r?.adSlots)} PA ${n(r?.playerAds)} AD ${p?.classList.contains('ad-showing')?'YES':'no'} T ${v?v.currentTime.toFixed(0):'none'}`},500);
