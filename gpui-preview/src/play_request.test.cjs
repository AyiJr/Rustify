const vm = require('node:vm');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = '/playlist/1234567890123456789012';
const js = fs.readFileSync(__dirname + '/play_request.js', 'utf8').replace('__TARGET_PATH__', JSON.stringify(path));
function test({origin='https://open.spotify.com', pathname=path, label='Play playlist', disabled=false, header=true, row=false, count=1, hidden=false}={}) {
  let clicks = 0;
  const make = () => ({disabled, matches: () => true, getAttribute: key => key === 'aria-label' ? label : null,
    getBoundingClientRect: () => ({width: hidden ? 0 : 44, height: 44}),
    closest: selector => selector.includes('tracklist-row') ? (row ? {} : null) : (header ? {} : null),
    click: () => { clicks++; }});
  const candidates = Array.from({length: count}, make);
  const value = vm.runInNewContext(js, {location:{origin,pathname}, document:{querySelector:()=>({querySelectorAll:()=>candidates})}, getComputedStyle:()=>({display:'block',visibility:'visible'})});
  return [value, clicks];
}
assert.deepEqual(test(), ['clicked', 1]);
assert.deepEqual(test({label:'Pause playlist'}), ['already-playing', 0]);
assert.deepEqual(test({label:'Putar playlist'}), ['clicked', 1]);
for (const opts of [{origin:'https://accounts.spotify.com'}, {pathname:'/search/test'}, {disabled:true}, {row:true}, {count:2}, {hidden:true}, {header:false}, {label:'Next'}, {count:0}]) assert.deepEqual(test(opts), ['waiting', 0]);
console.log('12 mocked DOM cases passed');
