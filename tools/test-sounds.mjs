import assert from "node:assert/strict";
import {soundMemory} from "../web/sounds.js";

const reports = [];
const sounds = soundMemory(() => 1000, used => reports.push(used));
const buffer = length => ({length, numberOfChannels:1});
const load = (id, length, hash = "a") => sounds.load(id, hash, async () => buffer(length));

// 400 + 400 bytes fit. A third sound drops the one used longest ago.
const first = await load("first", 100).buffer;
await load("second", 100).buffer;
assert.equal(sounds.used, 800);
assert.equal(await load("first", 100).buffer, first, "a cached sound is decoded once");
await load("third", 100).buffer;
assert.deepEqual(sounds.ids, ["first", "third"]);
assert.equal(sounds.used, 800);

// A playing sound keeps its samples after its entry is dropped, and counts once.
sounds.hold(first);
assert.equal(sounds.used, 800);
sounds.drop("first");
assert.equal(sounds.used, 800);
assert.equal(sounds.admit(buffer(200)), false, "samples in use cannot be dropped for another sound");
sounds.release(first);
assert.equal(sounds.used, 0, "the attempt dropped the idle third sound");

// A sound above the limit plays from no cache, and a new source replaces the old one.
const large = buffer(300);
await sounds.load("large", "a", async () => large).buffer;
assert.equal(sounds.used, 0);
assert.deepEqual(sounds.ids, []);
await load("edited", 50).buffer;
await load("edited", 100, "b").buffer;
assert.equal(sounds.used, 400);
sounds.drop("edited");
assert.equal(sounds.used, 0);
assert.equal(reports.at(-1), 0);
console.log("Sound memory passed.");
