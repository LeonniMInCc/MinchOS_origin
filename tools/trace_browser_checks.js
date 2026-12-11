// Run in the real report page; assertions derive from its captured data.
(() => {
  const $ = id => document.getElementById(id), D = window.traceReport.data, checks = [];
  function check(name, ok, detail) {
    checks.push({name, ok: !!ok, detail});
    if (!ok) throw Error(name + ': ' + JSON.stringify(detail));
  }
  function change(id, value) {
    $(id).value = value;
    $(id).dispatchEvent(new Event('change', {bubbles: true}));
  }
  check('complete normal capture', D.complete && D.status === 'ok' && !D.warnings.length);
  for (const threshold of [15000, 1000, 0]) {
    change('fold', String(threshold));
    const actual = $('timeline').querySelectorAll('rect[fill="url(#fold-pattern)"]').length;
    const expected = threshold ? D.idle.filter(([a,b]) => b-a > threshold).length : 0;
    check('idle folds ' + threshold, actual === expected, {actual, expected, info: $('foldInfo').textContent});
  }
  change('fold', '15000');
  const width = Number($('timeline').querySelector('svg').getAttribute('width'));
  $('zoom').value = '3'; $('zoom').dispatchEvent(new Event('input'));
  check('zoom', Number($('timeline').querySelector('svg').getAttribute('width')) > width * 2);
  $('zoom').value = '1'; $('zoom').dispatchEvent(new Event('input'));
  for (const reason of [...new Set(D.processes.flatMap(p => p.blocks.map(b => b.reason)))]) {
    const expected = D.processes.reduce((n,p) => n + p.blocks.filter(b => b.reason === reason).length, 0);
    check('block marker ' + reason, $('timeline').querySelectorAll('circle[data-reason="'+reason+'"]').length === expected, {expected});
  }
  const parent = D.processes.find(p => p.name === '19philosophers' && p.layouts.length > 1);
  change('process', parent.uid);
  check('snapshot selector', $('layout').options.length === parent.layouts.length);
  for (let i = 0; i < parent.layouts.length; i++) {
    change('layout', String(i));
    check('snapshot rows ' + i, $('areas').children.length === parent.layouts[i].areas.length);
  }
  check('exact SV39 top pages', $('areas').textContent.includes('0xffffffffffffe000') && $('areas').textContent.includes('0xfffffffffffff000'));
  check('frame recovery', D.memory.baseline.used === D.memory.final.used && $('frameInfo').textContent.includes(D.memory.final.used + ' 页'));
  $('next').click(); check('next syscall page', $('pageInfo').textContent.startsWith('2 /'));
  $('prev').click(); check('previous syscall page', $('pageInfo').textContent.startsWith('1 /'));
  // The philosopher parent forks/waits; its children actually lock.
  const child = D.processes.find(p => p.name === '19philosophers' && D.calls.some(c => c.uid === p.uid && c.id === 1011));
  change('callsProcess', child.uid); change('callsType', '1011');
  const expected = D.calls.filter(c => c.uid === child.uid && c.id === 1011).length;
  check('nonempty syscall filter', expected > 0 && $('calls').children.length === Math.min(50, expected), {uid: child.uid, expected, rows: $('calls').children.length});
  change('callsType', '172');
  check('empty syscall filter', !$('calls').children.length && $('next').disabled && $('prev').disabled);
  change('callsType', ''); change('callsProcess', '');
  const button = $('tree').querySelector('button'); button.click();
  check('tree selection', $('process').value === button.dataset.uid && button.getAttribute('aria-pressed') === 'true');
  const label = $('timeline').querySelector('text[data-uid="' + parent.uid + '"]');
  label.focus(); label.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));
  check('keyboard selection', $('process').value === parent.uid);
  const svg = $('timeline').querySelector('svg'), axisWidth = Number(svg.getAttribute('width'));
  check('axis labels fit', [...svg.querySelectorAll('text[y="18"]')].every(e => {
    const b = e.getBBox(); return b.x >= 0 && b.x + b.width <= axisWidth;
  }));
  const axisLabels = [...svg.querySelectorAll('text')].filter(e => e.getAttribute('y') === '18').map(e => {
    const b = e.getBBox(); return {text: e.textContent, left: b.x, right: b.x + b.width};
  });
  check('axis endpoints labeled', axisLabels.length >= 2 && axisLabels[0].text === '0 ms' && axisLabels.at(-1).text === new Intl.NumberFormat('zh-CN', {maximumFractionDigits: 2}).format((D.end - D.start) / 1000) + ' ms', axisLabels);
  check('axis labels do not overlap', axisLabels.every((e, i) => i === 0 || axisLabels[i - 1].right + 4 <= e.left), axisLabels);
  const clipLeft = $('timeline').scrollLeft, clipRight = clipLeft + $('timeline').clientWidth;
  check('axis labels avoid clipped chart edges', axisLabels.every(e => e.right <= clipLeft || e.left >= clipRight || (e.left >= clipLeft && e.right <= clipRight)), {clipLeft, clipRight, axisLabels});
  const timeline = $('timeline'), savedScroll = timeline.scrollLeft;
  timeline.scrollLeft = timeline.scrollWidth - timeline.clientWidth;
  timeline.dispatchEvent(new Event('scroll'));
  const scrollLeft = timeline.scrollLeft, scrollRight = scrollLeft + timeline.clientWidth;
  const scrolledLabels = [...timeline.querySelectorAll('svg text')].filter(e => e.getAttribute('y') === '18').map(e => {
    const b = e.getBBox(); return {left: b.x, right: b.x + b.width};
  });
  check('scrolled axis labels avoid clipped edges', scrolledLabels.every(e => e.right <= scrollLeft || e.left >= scrollRight || (e.left >= scrollLeft && e.right <= scrollRight)), {scrollLeft, scrollRight, scrolledLabels});
  timeline.scrollLeft = savedScroll; timeline.dispatchEvent(new Event('scroll'));
  check('no page overflow', document.documentElement.scrollWidth <= innerWidth);
  check('no JS errors', !(window.__qa_errors || []).length, window.__qa_errors);
  return {viewport: {width: innerWidth, height: innerHeight}, checks, events: D.stats.events, processes: D.processes.length};
})()
