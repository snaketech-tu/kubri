// Remote access at this computer, as the desktop app runs it (kubri-server's `remote` module).

import type { AuditEntry } from '../team';
import type { Approval } from './generated/Approval';
import type { DeviceAccess } from './generated/DeviceAccess';
import type { DeviceContexts } from './generated/DeviceContexts';
import type { DeviceRights } from './generated/DeviceRights';
import type { PairingOffer } from './generated/PairingOffer';
import type { PairingRequest } from './generated/PairingRequest';
import type { Qr } from './generated/Qr';
import type { RemoteAccessState } from './generated/RemoteAccessState';
import type { RemoteAccount } from './generated/RemoteAccount';
import type { RemoteBlocked } from './generated/RemoteBlocked';
import type { RemoteDevice } from './generated/RemoteDevice';
import type { RemoteExposure } from './generated/RemoteExposure';
import type { RemoteProblem } from './generated/RemoteProblem';
import type { RemoteProvider } from './generated/RemoteProvider';
import type { RemotePublished } from './generated/RemotePublished';
import type { RemoteReadiness } from './generated/RemoteReadiness';
import type { RemoteStatus } from './generated/RemoteStatus';
import type { RemoteStopped } from './generated/RemoteStopped';

export type {
	Approval,
	DeviceAccess,
	DeviceContexts,
	DeviceRights,
	PairingOffer,
	PairingRequest,
	Qr,
	RemoteAccessState,
	RemoteAccount,
	RemoteBlocked,
	RemoteDevice,
	RemoteExposure,
	RemoteProblem,
	RemoteProvider,
	RemotePublished,
	RemoteReadiness,
	RemoteStatus,
	RemoteStopped
};

/** Remote access to the Kubri on this computer, for the user's other devices. */
export interface RemoteApi {
	state(): Promise<RemoteAccessState>;
	/** Whether `provider` can publish with `exposure` now. */
	check(provider: RemoteProvider, exposure: RemoteExposure): Promise<RemoteReadiness>;
	/** Publishes Kubri; what keeps it from being published, or null. */
	start(provider: RemoteProvider, exposure: RemoteExposure): Promise<RemoteBlocked | null>;
	/** Takes the address down and signs every device out. */
	stop(): Promise<void>;
	/** A new QR code for pairing a device. */
	offer(): Promise<PairingOffer>;
	/** Adds the device that asks, with what it may do, or turns it away with null. */
	answer(id: string, approval: Approval | null): Promise<void>;
	remove(id: string): Promise<void>;
	/** Approves a device for another 30 days. */
	extend(id: string): Promise<void>;
	/** What devices did since Kubri started, newest first. */
	activity(): Promise<AuditEntry[]>;
}
