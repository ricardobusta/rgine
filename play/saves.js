// Keep versioned slot updates, schema migrations, and operation receipts inside IndexedDB transactions.
const CHECKPOINT_VERSION = 1;

export async function openSaves(gameId) {
    const db = await new Promise((resolve, reject) => {
        const request = indexedDB.open("rgine:" + gameId, 1);
        request.onupgradeneeded = () => {
            request.result.createObjectStore("slots");
            request.result.createObjectStore("operations");
        };
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error);
    });
    const store = {
        close() { db.close(); },
        // Checkpoints replace one complete snapshot. No transaction receipts
        // are needed because repeating the same write is idempotent.
        checkpoint(payload) {
            return store.replace("checkpoint", CHECKPOINT_VERSION, payload);
        },
        async loadCheckpoint() {
            const record = await store.load("checkpoint");
            if (record === undefined) return undefined;
            if (record?.version !== CHECKPOINT_VERSION) {
                throw new Error("Unsupported checkpoint record version");
            }
            const payload = record.payload;
            if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
                throw new Error("Invalid checkpoint payload");
            }
            return payload;
        },
        load(slot) {
            return new Promise((resolve, reject) => {
                const read = db.transaction("slots").objectStore("slots").get(slot);
                read.onsuccess = () => resolve(read.result);
                read.onerror = () => reject(read.error);
            });
        },
        migrate(slot, version, update) {
            return new Promise((resolve, reject) => {
                if (!slot || !Number.isInteger(version) || version <= 0 || typeof update !== "function") {
                    throw new Error("Invalid save migration");
                }
                const tx = db.transaction("slots", "readwrite");
                const slots = tx.objectStore("slots");
                const current = slots.get(slot);
                let record;
                let failure;
                tx.onabort = () => reject(failure ?? tx.error);
                tx.oncomplete = () => resolve(record);
                current.onsuccess = () => {
                    try {
                        const old = current.result ?? {version:0,payload:null};
                        if (old.version > version) throw new Error("Newer save schema");
                        if (old.version === version) {
                            record = old;
                            return;
                        }
                        const payload = update(old.version, old.payload);
                        if (payload === undefined || payload instanceof Promise) {
                            throw new Error("Save migration must synchronously return a value");
                        }
                        record = {version,payload};
                        slots.put(record, slot);
                    } catch (error) {
                        failure = error;
                        tx.abort();
                    }
                };
            });
        },
        replace(slot, version, payload) {
            return new Promise((resolve, reject) => {
                if (!slot || !Number.isInteger(version) || version <= 0) {
                    throw new Error("Invalid save replacement");
                }
                const tx = db.transaction("slots", "readwrite");
                const slots = tx.objectStore("slots");
                const current = slots.get(slot);
                let failure;
                tx.onabort = () => reject(failure ?? tx.error);
                tx.oncomplete = () => resolve();
                current.onsuccess = () => {
                    try {
                        if (current.result?.version > version) throw new Error("Newer save schema");
                        slots.put({version,payload}, slot);
                    } catch (error) {
                        failure = error;
                        tx.abort();
                    }
                };
            });
        },
        transact(slot, operation, version, update) {
            return new Promise((resolve, reject) => {
                if (!slot || !operation || !Number.isInteger(version) || version <= 0) {
                    throw new Error("Invalid save transaction");
                }
                const tx = db.transaction(["slots", "operations"], "readwrite");
                const slots = tx.objectStore("slots");
                const operations = tx.objectStore("operations");
                const receipt = operations.get([slot, operation]);
                const current = slots.get(slot);
                let payload;
                let failure;
                tx.onabort = () => reject(failure ?? tx.error);
                tx.oncomplete = () => resolve(payload);
                current.onsuccess = () => {
                    try {
                        if (receipt.result) {
                            if (receipt.result.version !== version) throw new Error("Operation schema mismatch");
                            payload = receipt.result.payload;
                            return;
                        }
                        const old = current.result ?? {version: 0, payload: null};
                        if (old.version > version) throw new Error("Newer save schema");
                        payload = update(old.version, old.payload);
                        if (payload === undefined || payload instanceof Promise) {
                            throw new Error("Save update must synchronously return a value");
                        }
                        slots.put({version, payload}, slot);
                        operations.put({version, payload}, [slot, operation]);
                    } catch (error) {
                        failure = error;
                        tx.abort();
                    }
                };
            });
        }
    };
    return store;
}
