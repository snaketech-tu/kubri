/**
 * Whether the main pointer is a finger, as on a phone or tablet: no hover and a coarse pointer.
 * There, focusing a field opens the on-screen keyboard, which covers half of what it is for.
 */
export function touchScreen(): boolean {
	return typeof matchMedia === 'function' && matchMedia('(hover: none) and (pointer: coarse)').matches;
}
