import {initSync, decode_media} from "./rgine_render.js";

// A batch owns its own heap. The host terminates this worker after handoff
// or cancellation, including while a large decoder is running.
self.onmessage = ({data:{module, entries}}) => {
    initSync({module});
    const batch = new Map();
    const buffers = [];
    for (const [path, bytes] of entries) {
        try {
            const result = decode_media(path, bytes);
            batch.set(path, result);
            buffers.push(result[1].buffer);
            self.postMessage({decoded:batch.size});
        } catch (error) {
            self.postMessage({error:path+" — "+error.message});
            return;
        }
    }
    self.postMessage({batch}, buffers);
};
