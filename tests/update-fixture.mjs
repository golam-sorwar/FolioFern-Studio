// An isolated application and a throwaway in-memory signing key. Never reads the user's keys.
// With `linux` the package is a single program, and three more are signed that can't be installed.
import { execFileSync } from 'node:child_process';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
const root = fileURLToPath(new URL('../', import.meta.url));
const version = JSON.parse(readFileSync(join(root, 'apps/desktop/package.json'))).version;
const { publicKey, privateKey } = generateKeyPairSync('ed25519');
const id = randomBytes(8);
const base64 = (...parts) => Buffer.concat(parts.map(p => Buffer.from(p))).toString('base64');
const pub = base64('Ed', id, publicKey.export({format:'der',type:'spki'}).subarray(-32));
writeFileSync('test.pub', base64('untrusted comment: test public key\n' + pub + '\n'));
const linux = process.argv[2] === 'linux';
const exe='QuireHut.app/Contents/MacOS/QuireHut';
for (const stage of ['installed','new']) {
  mkdirSync(stage+'/QuireHut.app/Contents/MacOS',{recursive:true});
  writeFileSync(stage+'/'+exe, '#!/bin/sh\necho '+stage+'\n',{mode:0o755});
}
execFileSync('tar',['-czf','update.tar.gz','-C','new','QuireHut.app'],{env:{...process.env,COPYFILE_DISABLE:'1'}});
function signed(file) {
  const sig=sign(null,createHash('blake2b512').update(readFileSync(file)).digest(),privateKey);
  const comment='timestamp:1700000000\tfile:'+file+'\tversion:'+version;
  const seal=sign(null,Buffer.concat([sig,Buffer.from(comment)]),privateKey);
  return base64('untrusted comment: test\n'+base64('ED',id,sig)+'\ntrusted comment: '+comment+'\n'+base64(seal)+'\n');
}
if (linux) {
  const header = Buffer.alloc(64);
  header.write('\x7fELF\x02\x01');
  header.write('AI\x02',8);
  header.writeUInt16LE(62,18);
  writeFileSync('installed/QuireHut.AppImage', header, {mode:0o755});
  // Synthetic layout only. The last section ends after the table.
  const runtime = Buffer.alloc(256);
  header.copy(runtime);
  runtime.writeBigUInt64LE(64n,40);
  runtime.writeUInt16LE(64,58);
  runtime.writeUInt16LE(2,60);
  runtime.writeBigUInt64LE(192n,128+24);
  runtime.writeBigUInt64LE(64n,128+32);
  const filesystem = randomBytes(4<<20);
  filesystem.write('hsqs');
  filesystem.writeUInt16LE(4,28);
  filesystem.writeBigUInt64LE(BigInt(filesystem.length),40);
  filesystem.writeBigUInt64LE(96n,64);
  filesystem.writeBigUInt64LE(120n,72);
  const image = Buffer.concat([runtime,filesystem]);
  writeFileSync('update.bin', image);
  writeFileSync('short.bin', image.subarray(0,-1));
  writeFileSync('notes.txt', 'signed, but not a program. '.repeat(4));
  writeFileSync('readme', 'signed, but no program inside');
  execFileSync('tar',['-czf','empty.tar.gz','readme']);
  for (const file of ['notes.txt','empty.tar.gz','short.bin']) writeFileSync(file+'.sig', signed(file));
}
const data=readFileSync(linux ? 'update.bin' : 'update.tar.gz');
const signature=signed(linux ? 'update.bin' : 'update.tar.gz');
for(const suffix of ['macos-apple-silicon.app.tar.gz','macos-intel.app.tar.gz','linux-x64.deb','linux-x64.AppImage','windows-x64-setup.exe']){
  writeFileSync('QuireHut-'+suffix,data);
  writeFileSync('QuireHut-'+suffix+'.sig',signature);
}
execFileSync(process.execPath,[join(root,'scripts/updates.mjs'),'.']);
