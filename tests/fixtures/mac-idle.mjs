// The app process only. WebKit services can have different parents.
import { execFileSync } from 'node:child_process';
import { setTimeout as wait } from 'node:timers/promises';

export async function measureIdle(child, seconds = 60) {
  if (process.platform !== 'darwin' || !Number.isInteger(child.pid)) throw Error('Expected a running Mac application');
  function sample() {
    if (child.exitCode !== null || child.signalCode !== null) throw Error('The application closed during sampling');
    const line = execFileSync('/bin/ps', ['-p', String(child.pid), '-o', 'time=,rss='], { encoding: 'utf8' });
    const [elapsed, rss] = line.trim().split(/\s+/);
    const cpu = elapsed.split(':').reduce((n, part) => n * 60 + Number(part), 0);
    if (!Number.isFinite(cpu) || !(Number(rss) > 0)) throw Error('Missing process measurement');
    return { at: performance.now(), cpu, rss: Number(rss) };
  }
  const first = sample();
  const values = [first.rss];
  let last = first;
  while (last.at - first.at < seconds * 1000) {
    await wait(5000);
    last = sample();
    values.push(last.rss);
  }
  const elapsed = (last.at - first.at) / 1000;
  console.log(`Main process over ${elapsed.toFixed(2)} s, ${(100 * (last.cpu - first.cpu) / elapsed).toFixed(3)}% of one core. RSS KiB every 5 s: ${values.join(', ')}`);
}
