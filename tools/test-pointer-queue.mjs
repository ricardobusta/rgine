import assert from "node:assert/strict";
import {queuePointer} from "../web/controls.js";

const contacts = [];
for (const id of [1, 2]) queuePointer(contacts, {id, phase:"down", x:0});
for (let x = 0; x < 100; x++) for (const id of [1, 2]) queuePointer(contacts, {id, phase:"move", x});
assert.deepEqual(contacts.map(({id, phase, x}) => [id, phase, x]),
    [[1, "down", 0], [2, "down", 0], [1, "move", 99], [2, "move", 99]]);
queuePointer(contacts, {id:1, phase:"up", x:99});
queuePointer(contacts, {id:1, phase:"move", x:5});
assert.equal(contacts.length, 6, "a move after a release stays separate");
console.log("Pointer queueing passed.");
