import { EventEmitter } from "node:events";
import type { Config } from "./config";
export * from "./types";

const DEFAULT_TTL = 60_000;

/** Options for the store. */
export interface StoreOptions {
  ttl?: number;
  onEvict(key: string): void;
}

export type Entry<T> = { value: T; expires: number };

export enum Mode { Fast, Safe }

// Keeps values until they expire.
@Injectable()
export class Store<T> extends EventEmitter {
  private readonly items = new Map<string, Entry<T>>();
  #hits = 0;

  constructor(private config: Config) {
    super();
  }

  /**
   * Reads one value.
   */
  @Trace("get")
  async get(
    key: string, // cache key
    fallback?: () => Promise<T>,
  ): Promise<T | undefined> {
    const isFresh = (e: Entry<T>) => e.expires > Date.now();
    return undefined;
  }

  private purge = (): void => {};
}

export const createStore = <T,>(config: Config): Store<T> => new Store<T>(config);

export const LIMITS = {
  max: 10,
  describe(): string {
    return "limits";
  },
  more: "................................................................................",
};

function helper(a: number, b = 2) {
  return a + b;
}

export default helper;
export { DEFAULT_TTL as ttl };
