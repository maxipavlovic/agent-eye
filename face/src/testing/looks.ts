import type { ComponentType } from 'preact';
import { Root as InkRoot } from '../looks/ink/Root';
import { Root as IrisRoot } from '../looks/iris/Root';
import type { Store } from '../store';

/** The looks a shared part is tested under, each with the `Root` its page draws: `describe.each(LOOKS)('$name', ({ Root }) => …)`. */
export const LOOKS: Array<{ name: string; Root: ComponentType<{ store: Store }> }> = [
  { name: 'ink', Root: InkRoot },
  { name: 'iris', Root: IrisRoot },
];
