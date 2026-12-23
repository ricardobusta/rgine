import assert from "node:assert/strict";
import {Bindings, GamepadInput} from "../web/bindings.js";
import {queuePointer} from "../web/controls.js";

const standard = button => ({mapping:"standard", button});
const raw = (device, button) => ({mapping:"raw", device, button});
const defaults = {
    jump:{keyboard:["Space"], gamepad:[standard(0)]},
    use:{keyboard:["KeyE"], gamepad:[standard(2)]},
};
const bindings = new Bindings(defaults);
assert.throws(() => bindings.assign("jump", "keyboard", "KeyE"), /already bound to use/);
assert.equal(bindings.action("keyboard", "Space"), "jump");
bindings.assign("jump", "keyboard", "KeyJ");
assert.equal(bindings.action("keyboard", "Space"), undefined);
assert.equal(bindings.action("keyboard", "KeyJ"), "jump");
bindings.assign("use", "gamepad", raw("Test joystick", 2));
assert.equal(bindings.action("gamepad", raw("Test joystick", 2)), "use");
assert.equal(bindings.action("gamepad", raw("Another joystick", 2)), undefined);
assert.throws(() => bindings.assign("jump", "gamepad", raw("Test joystick", 2)), /already bound/);
bindings.assign("jump", "gamepad", undefined);
const restored = new Bindings(defaults);
const serialized = JSON.parse(JSON.stringify(bindings.preferences));
restored.restore(serialized);
assert.deepEqual(restored.controls, bindings.controls);
assert.throws(() => restored.restore({jump:{keyboard:["KeyE"]}}), /already bound/);
assert.deepEqual(restored.controls, bindings.controls);
restored.reset();
assert.deepEqual(restored.controls, defaults);

function pad({mapping="standard", id="Test controller", pressed=[], axes=[0,0]}={}) {
    return {index:0, connected:true, mapping, id, axes,
        buttons:Array.from({length:16}, (_, i) => ({pressed:pressed.includes(i)}))};
}
const input = new GamepadInput();
assert.deepEqual(input.sample([pad({pressed:[0], axes:[.5,0]})]), {held:[], pressed:[], analog:[0,0]});
assert.deepEqual(input.sample([pad()]).analog, [0,0]);
let sample = input.sample([pad({pressed:[0], axes:[.5,0]})]);
assert.deepEqual(sample.pressed, [standard(0)]);
assert.deepEqual(sample.held, [standard(0)]);
assert(sample.analog[0] > 0 && sample.analog[0] < .5);
assert.deepEqual(input.sample([pad({pressed:[0]})]).pressed, []);
assert.deepEqual(input.sample([]), {held:[],pressed:[],analog:[0,0]});
assert.deepEqual(input.sample([pad({pressed:[0]})]).held, []);
input.sample([pad({mapping:"", id:"Test joystick"})]);
sample = input.sample([pad({mapping:"", id:"Test joystick", pressed:[2], axes:[1,1]})]);
assert.deepEqual(sample.pressed, [raw("Test joystick", 2)]);
assert.deepEqual(sample.analog, [0,0]);
const contacts = [];
for (const id of [1, 2]) queuePointer(contacts, {id, phase:"down", x:0});
for (let x = 0; x < 100; x++) for (const id of [1, 2]) queuePointer(contacts, {id, phase:"move", x});
assert.deepEqual(contacts.map(({id, phase, x}) => [id, phase, x]),
    [[1, "down", 0], [2, "down", 0], [1, "move", 99], [2, "move", 99]]);
queuePointer(contacts, {id:1, phase:"up", x:99});
queuePointer(contacts, {id:1, phase:"move", x:5});
assert.equal(contacts.length, 6, "a move after a release stays separate");
console.log("Input defaults, edits, conflict rejection, preference round trip, reset, controller edges and pointer queueing passed.");
