// Keep versioned slot updates, schema migrations, and operation receipts inside IndexedDB transactions.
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
    return {
        close() { db.close(); },
        // Checkpoints replace one complete snapshot. No transaction receipts
        // are needed because repeating the same write is idempotent.
        checkpoint(payload) {
            return new Promise((resolve, reject) => {
                const tx = db.transaction("slots", "readwrite");
                tx.oncomplete = () => resolve();
                tx.onabort = () => reject(tx.error);
                tx.objectStore("slots").put({version: 1, payload}, "checkpoint");
            });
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
                    if (current.result?.version > version) {
                        failure = new Error("Newer save schema");
                        tx.abort();
                        return;
                    }
                    slots.put({version,payload}, slot);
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
}
