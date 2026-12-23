// Decoded sounds of the page. The cache and each playing source hold a buffer.
// Its samples count once, until the last holder lets go.
export function soundMemory(limit, report) {
    const holders = new Map();
    const cache = new Map();
    let used = 0;
    const size = buffer => buffer.length * buffer.numberOfChannels * 4;

    function hold(buffer) {
        if (!holders.has(buffer)) used += size(buffer);
        holders.set(buffer, (holders.get(buffer) ?? 0) + 1);
        report(used);
    }

    function release(buffer) {
        const count = holders.get(buffer);
        if (!count) return;
        if (count > 1) {
            holders.set(buffer, count - 1);
            return;
        }
        holders.delete(buffer);
        used -= size(buffer);
        report(used);
    }

    function drop(id) {
        const entry = cache.get(id);
        cache.delete(id);
        entry?.held.forEach(release);
    }

    // Drops the cached sounds that were used longest ago to make room. A
    // playing sound keeps its samples, so dropping its entry frees nothing.
    function admit(buffer, limitBytes = limit()) {
        if (holders.has(buffer)) return true;
        for (const [id, entry] of [...cache]) {
            if (used + size(buffer) <= limitBytes) break;
            if (entry.held.length && entry.held.every(held => holders.get(held) === 1)) drop(id);
        }
        return used + size(buffer) <= limitBytes;
    }

    return {
        hold, release, drop, admit,
        get used() { return used; },
        get ids() { return [...cache.keys()]; },
        get: id => cache.get(id),
        // `decode` returns a promise of the buffer.
        load(id, hash, decode) {
            let entry = cache.get(id);
            if (entry?.hash === hash) {
                // Insertion order is the order of use.
                cache.delete(id);
                cache.set(id, entry);
                return entry;
            }
            drop(id);
            entry = {hash, held:[]};
            entry.buffer = decode().then(buffer => {
                if (cache.get(id) !== entry) return buffer;
                if (admit(buffer)) this.keep(entry, buffer);
                else cache.delete(id);
                return buffer;
            });
            cache.set(id, entry);
            return entry;
        },
        keep(entry, buffer) {
            entry.held.push(buffer);
            hold(buffer);
        }
    };
}
