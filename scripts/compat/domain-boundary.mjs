// Compile the production domain in a crate without CHM, SQLite or host adapters.
// Copy the existing lockfile so offline Cargo keeps the project's serde versions.
import {execFileSync} from 'node:child_process';
import {copyFile,cp,mkdir,writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {isolated} from './common.mjs';

const root = new URL('../../',import.meta.url);
await isolated('domain',async ({project}) => {
  const src = join(project,'src');
  await mkdir(src);
  await copyFile(new URL('Cargo.lock',root),join(project,'Cargo.lock'));
  await copyFile(new URL('src/domain.rs',root),join(src,'domain.rs'));
  await cp(new URL('src/domain/',root),join(src,'domain'),{recursive:true});
  await writeFile(join(src,'lib.rs'),'#![allow(dead_code, unused_imports)]\nmod domain;\n');
  await writeFile(join(project,'Cargo.toml'),`[package]
name = "chm-domain-check"
version = "0.0.0"
edition = "2024"
publish = false

[dependencies]
serde = { version = "1", features = ["derive"] }

[dev-dependencies]
serde_json = "1"
`);
  // Use the local toolchain and dependency cache. Keep all build outputs
  // inside the disposable project, even if the parent has CARGO_TARGET_DIR.
  const options = {cwd:project,windowsHide:true,stdio:'inherit',
    env:{...process.env,CARGO_TARGET_DIR:join(project,'target')}};
  execFileSync('cargo',['check','--offline','--lib'],options);
  execFileSync('cargo',['test','--offline','--locked','--lib'],options);
});
