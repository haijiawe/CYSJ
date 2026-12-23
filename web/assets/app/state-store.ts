// 工作台 · 轻量订阅式状态容器。
//
// 现有代码大量直接写 `state.foo = value`，这里用 Proxy 保留这种写法，
// 同时把顶层字段变化合并到微任务里通知订阅者。嵌套对象仍按引用读取，
// 需要通知时请替换顶层字段或用 `patch`。

export type StateKey<T> = keyof T;
export type StateListener<T> = (state: T, changed: ReadonlySet<StateKey<T>>) => void;

export interface StateStore<T extends object> {
  readonly state: T;
  subscribe(listener: StateListener<T>): () => void;
  /** 一次写入多个顶层字段；同步赋值，通知仍合并到下一微任务。 */
  patch(patch: Partial<T>): void;
  /** 立即取出并清空待通知的字段集合，测试或手动刷新时使用。 */
  flush(): void;
}

export function createStateStore<T extends object>(initial: T): StateStore<T> {
  const listeners = new Set<StateListener<T>>();
  const pending = new Set<StateKey<T>>();
  let scheduled = false;

  const notify = () => {
    scheduled = false;
    if (pending.size === 0) return;
    const changed = new Set<StateKey<T>>(pending);
    pending.clear();
    for (const listener of [...listeners]) {
      listener(proxy, changed);
    }
  };

  const schedule = () => {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(notify);
  };

  const mark = (key: StateKey<T>) => {
    pending.add(key);
    schedule();
  };

  const proxy = new Proxy(initial, {
    set(target, key, value): boolean {
      if (typeof key === "symbol") {
        return Reflect.set(target, key, value);
      }
      const typedKey = key as StateKey<T>;
      const changed = !Object.is(target[typedKey], value);
      const ok = Reflect.set(target, key, value);
      if (ok && changed) mark(typedKey);
      return ok;
    },
  });

  return {
    state: proxy,
    subscribe(listener) {
      listeners.add(listener);
      return () => {
        listeners.delete(listener);
      };
    },
    patch(patch) {
      for (const key of Object.keys(patch) as StateKey<T>[]) {
        proxy[key] = patch[key] as T[StateKey<T>];
      }
    },
    flush() {
      if (pending.size > 0) {
        if (scheduled) {
          // 微任务已经排上，直接把内容同步通知出去，避免重复触发。
          scheduled = false;
        }
        notify();
      }
    },
  };
}