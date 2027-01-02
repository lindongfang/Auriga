import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { until, web, withEdge } from '../../../crates/auriga-node/tests/edge.mjs';

export { web };

async function pair(node, open) {
  const tab = await open(await node.pairing(true));
  await until(() => tab.read(() => document.querySelector('#status')?.dataset.state === 'unpaired'), 'pairing');
  await tab.read(() => document.querySelector('#submit').click());
  await until(() => tab.read(() => document.querySelector('.session .activity')?.textContent === '空闲'), 'new session');
  await tab.read(() => document.querySelector('.session').click());
  await until(() => tab.read(() => document.querySelector('#turn-status .activity')?.textContent === '空闲'), 'selection');
  return tab;
}

async function check(tab, status) {
  const label = status === 'running' ? '运行中' : '空闲';
  await until(async () => {
    const current = await tab.read(() => [
      document.querySelector('.session .activity')?.textContent,
      document.querySelector('#turn-status .activity')?.textContent,
      document.querySelector('#turn-status .turn-result')?.textContent,
      document.querySelector('#timeline')?.textContent.includes('wake-done'),
    ]);
    return current[0] === label && current[1] === label && current[2] === '主回合已完成'
      && (status !== 'idle' || current[3]);
  }, 'list, detail and result ' + status);
}

export async function pairedClients(node, dir, run) {
  function profile(width) {
    const temp = join(dir, 'edge-' + width);
    mkdirSync(temp);
    return { ...process.env, TEMP: temp, TMP: temp };
  }
  await withEdge(profile(1280), { width: 1280 }, async open => {
    const desktop = await pair(node, open);
    await withEdge(profile(390), { width: 390 }, async mobile => {
      const phone = await pair(node, mobile);
      await run(desktop, phone);
    });
  });
}

export async function clients(node, dir, run) {
  await pairedClients(node, dir, async (desktop, phone) => {
    await run(async (phase, status) => {
      await Promise.all([check(desktop, status), check(phone, status)]);
      if (phase === 'held') {
        const previous = await phone.read(() => performance.timeOrigin);
        await phone.act('Page.reload', { ignoreCache: true });
        await until(async () => await phone.read(() => performance.timeOrigin) > previous, 'new page');
        await check(phone, status);
      }
      console.log('PASS desktop + mobile', phase, status);
    });
  });
}
