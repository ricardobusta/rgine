// Exercise the shipped browser module with Node Web Crypto and local package reads.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

const root = resolve(process.argv[2]);
const project = JSON.parse(await readFile(join(root,"project.json")));
const { fetchBatch, indexFor, openMedia } = await import(pathToFileURL(join(root,"stream.js")));
const original = await readFile(process.argv[3]);
const path = "click.wav";
const address = project.files[path];
const sealed = await readFile(join(root,address));
assert.equal(JSON.parse(indexFor(project)).files[path],project.mediaEncryption.plaintext[address]);
assert.notEqual(JSON.parse(indexFor(project)).files[path],address);
assert.deepEqual(Buffer.from(await openMedia(project,address,sealed)),original);

const requested = [];
globalThis.fetch = async url => {
    requested.push(url);
    assert.match(url,/^\.\/[0-9a-f]{64}$/);
    return new Response(await readFile(join(root,url)));
};
const batch = await fetchBatch(project,["game.toml",path,path],undefined, ()=>{});
assert.deepEqual(Buffer.from(batch.get(path)),original);
assert.deepEqual(Buffer.from(batch.get("game.toml")),await readFile(join(root,project.files["game.toml"])));
assert.equal(requested.length,2);

const tampered = Buffer.from(sealed);
tampered[15] ^= 1;
await assert.rejects(openMedia(project,address,tampered), {name:"OperationError"});
const changedDigest = structuredClone(project);
changedDigest.mediaEncryption.plaintext[address] = "0".repeat(64);
await assert.rejects(openMedia(changedDigest,address,sealed), {name:"OperationError"});
console.log("Shipped Web Crypto loader opens local media and rejects modified ciphertext and metadata");
