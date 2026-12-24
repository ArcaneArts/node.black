// What stays on this device while the app is closed: answers, to show something
// at once and without a connection, and changes that were not sent yet.

export interface Keep {
  get(key: string): Promise<unknown>;
  set(key: string, value: unknown): Promise<void>;
  remove(key: string): Promise<void>;
  /** Everything whose key starts with this, in the order of the keys. */
  all(start: string): Promise<[key: string, value: unknown][]>;
  clear(): Promise<void>;
}

/** Forgets everything with the page. For tests. */
export function memoryKeep(): Keep {
  const kept = new Map<string, unknown>();
  return {
    get: async (key) => structuredClone(kept.get(key)),
    set: async (key, value) => void kept.set(key, structuredClone(value)),
    remove: async (key) => void kept.delete(key),
    all: async (start) => [...kept].filter(([key]) => key.startsWith(start)).sort(([a], [b]) => (a < b ? -1 : 1)).map(([key, value]) => [key, structuredClone(value)]),
    clear: async () => kept.clear(),
  };
}

/** In the browser's own storage. Use one name for each account, so nobody finds
 * what the last person had open. */
export function browserKeep(name: string): Keep {
  let opened: Promise<IDBDatabase> | null = null;
  const open = () => {
    opened ??= new Promise<IDBDatabase>((resolve, reject) => {
      const request = indexedDB.open(`node.black ${name}`, 1);
      request.onupgradeneeded = () => request.result.createObjectStore('kept');
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    return opened;
  };
  const use = async <T>(mode: IDBTransactionMode, does: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> => {
    const store = (await open()).transaction('kept', mode).objectStore('kept');
    return new Promise((resolve, reject) => {
      const request = does(store);
      const { transaction } = store;
      // A write counts once the transaction is through, not when it is asked.
      if (mode === 'readwrite') transaction.oncomplete = () => resolve(request.result);
      else request.onsuccess = () => resolve(request.result);
      transaction.onerror = () => reject(transaction.error);
      transaction.onabort = () => reject(transaction.error);
    });
  };
  return {
    get: (key) => use<unknown>('readonly', (store) => store.get(key)),
    set: async (key, value) => void (await use('readwrite', (store) => store.put(value, key))),
    remove: async (key) => void (await use('readwrite', (store) => store.delete(key))),
    all: async (start) => {
      const range = IDBKeyRange.bound(start, `${start}\uffff`);
      const [keys, values] = await Promise.all([use('readonly', (store) => store.getAllKeys(range)), use<unknown[]>('readonly', (store) => store.getAll(range))]);
      return keys.map((key, i) => [String(key), values[i]]);
    },
    clear: async () => void (await use('readwrite', (store) => store.clear())),
  };
}
