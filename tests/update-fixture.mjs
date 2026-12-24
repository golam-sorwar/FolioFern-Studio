// An isolated macOS application and a throwaway in-memory signing key. Never reads the user's keys.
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
const exe='QuireHut.app/Contents/MacOS/QuireHut';
for (const stage of ['installed','new']) {
  mkdirSync(stage+'/QuireHut.app/Contents/MacOS',{recursive:true});
  writeFileSync(stage+'/'+exe, '#!/bin/sh\necho '+stage+'\n',{mode:0o755});
}
execFileSync('tar',['-czf','update.tar.gz','-C','new','QuireHut.app'],{env:{...process.env,COPYFILE_DISABLE:'1'}});
const data=readFileSync('update.tar.gz');
const sig=sign(null,createHash('blake2b512').update(data).digest(),privateKey);
const comment='timestamp:1700000000\tfile:update.tar.gz\tversion:'+version;
const seal=sign(null,Buffer.concat([sig,Buffer.from(comment)]),privateKey);
const signature=base64('untrusted comment: test\n'+base64('ED',id,sig)+'\ntrusted comment: '+comment+'\n'+base64(seal)+'\n');
for(const suffix of ['macos-apple-silicon.app.tar.gz','macos-intel.app.tar.gz','linux-x64.deb','linux-x64.AppImage','windows-x64-setup.exe']){
  writeFileSync('QuireHut-'+suffix,data);
  writeFileSync('QuireHut-'+suffix+'.sig',signature);
}
execFileSync(process.execPath,[join(root,'scripts/updates.mjs'),'.']);
