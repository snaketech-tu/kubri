// The calls of the core's call table (`crates/kubri-core/src/call.rs`), typed from the Rust
// types: each backend only says how a request reaches the core.

import type { KindSchema } from '../schema';
import type { Request } from './generated/Request';
import type { Responses } from './generated/Responses';
import type { JsonValue } from './generated/serde_json/JsonValue';
import type { KubeObject, ObjectRef, ResourceRef } from './types';

export type CallName = Request['call'];
/** `Omit` for each member of a union, so that requests made of several shapes keep them. */
type OmitEach<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;

/** Calls whose JSON the UI knows more about than the core's `serde_json::Value`. */
interface Typed {
	getObject: { args: { target: ObjectRef }; answer: KubeObject };
	getObjectElsewhere: { args: { target: ObjectRef }; answer: KubeObject };
	replaceObject: { args: { target: ObjectRef; value: KubeObject }; answer: KubeObject };
	patchObject: { args: { target: ObjectRef; patch: unknown }; answer: KubeObject };
	renderView: { args: { resource: ResourceRef; object: unknown }; answer: Responses['renderView'] };
	schema: { args: { resource: ResourceRef }; answer: KindSchema | null };
}

export type CallArgs<C extends CallName> = C extends keyof Typed
	? Typed[C]['args']
	: OmitEach<Extract<Request, { call: C }>, 'call'>;
/** What a call answers; calls that answer nothing resolve with nothing. */
export type Answer<C extends CallName> = C extends keyof Typed
	? Typed[C]['answer']
	: Responses[C] extends null
		? undefined
		: Responses[C];

/** Makes a call by name, with its arguments; calls without arguments take none. */
export type Call = <C extends CallName>(
	call: C,
	...args: keyof CallArgs<C> extends never ? [] : [CallArgs<C>]
) => Promise<Answer<C>>;

/** Sends one request to the core and resolves with its answer. */
export type Transport = (request: Request) => Promise<unknown>;

export function caller(send: Transport): Call {
	return (call, ...args) => send({ call, ...(args[0] as Record<string, JsonValue> | undefined) } as Request) as never;
}
