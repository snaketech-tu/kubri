/**
 * Kubernetes objects as the UI reads them. They come from the cluster as they are, of any kind,
 * so these types name only the fields Kubri uses, and nearly all of them may be missing. Name a
 * field here before reading it; a kind's other fields are `unknown`.
 */

export interface OwnerReference {
	apiVersion?: string;
	kind: string;
	name: string;
	uid?: string;
	controller?: boolean;
}

export interface ContainerPort {
	name?: string;
	containerPort: number;
	protocol?: string;
}

interface KeyRef {
	name?: string;
	key: string;
}

export interface EnvVar {
	name: string;
	valueFrom?: { secretKeyRef?: KeyRef; configMapKeyRef?: KeyRef };
}

export interface Container {
	name: string;
	image?: string;
	ports?: ContainerPort[];
	env?: EnvVar[];
	resources?: { requests?: Record<string, string | number>; limits?: Record<string, string | number> };
}

/** An instance of a container that ended. */
export interface Terminated {
	exitCode: number;
	reason?: string;
	message?: string;
}

/** One of the three is set. */
export type ContainerState = {
	waiting?: { reason?: string; message?: string };
	running?: object;
	terminated?: Terminated;
};

export interface ContainerStatus {
	name: string;
	image?: string;
	ready?: boolean;
	restartCount?: number;
	state?: ContainerState;
	lastState?: ContainerState;
}

export interface Condition {
	type: string;
	status: string;
	reason?: string;
	message?: string;
	lastTransitionTime?: string;
}

export interface ServicePort {
	name?: string;
	port: number;
	targetPort?: number | string;
	nodePort?: number;
	protocol?: string;
	appProtocol?: string;
}

export interface PodSpec {
	containers?: Container[];
	initContainers?: Container[];
	ephemeralContainers?: Container[];
	nodeName?: string;
	serviceAccountName?: string;
	imagePullSecrets?: { name?: string }[];
	[key: string]: unknown;
}

export interface PodTemplate {
	metadata?: { labels?: Record<string, string>; annotations?: Record<string, string> };
	spec?: PodSpec;
}

/** The spec of any kind: a pod's own, a workload's, a Service's or a custom resource's. */
export interface ObjectSpec extends PodSpec {
	replicas?: number;
	/** The pods of a workload; a Service has the labels right in it. */
	selector?: { matchLabels?: Record<string, string>; [key: string]: unknown };
	strategy?: { type?: string };
	template?: PodTemplate;
	type?: string;
	clusterIP?: string;
	ports?: ServicePort[];
}

/** The status of any kind. */
export interface ObjectStatus {
	phase?: string;
	conditions?: Condition[];
	podIP?: string;
	qosClass?: string;
	containerStatuses?: ContainerStatus[];
	initContainerStatuses?: ContainerStatus[];
	replicas?: number;
	readyReplicas?: number;
	updatedReplicas?: number;
	availableReplicas?: number;
	/** The ControllerRevision a StatefulSet moves to. */
	updateRevision?: string;
	nodeInfo?: { kubeletVersion: string; osImage: string; architecture: string; containerRuntimeVersion: string };
	[key: string]: unknown;
}

export interface ObjectMeta {
	name: string;
	namespace?: string;
	uid?: string;
	resourceVersion?: string;
	creationTimestamp?: string;
	deletionTimestamp?: string;
	labels?: Record<string, string>;
	annotations?: Record<string, string>;
	ownerReferences?: OwnerReference[];
	managedFields?: unknown[];
	[key: string]: unknown;
}

export interface KubeObject {
	apiVersion?: string;
	kind?: string;
	metadata: ObjectMeta;
	spec?: ObjectSpec;
	status?: ObjectStatus;
	/** What a Role or ClusterRole allows. */
	rules?: PolicyRule[];
	/** Whom a RoleBinding or ClusterRoleBinding names, and the role it gives them. */
	subjects?: { kind: string; name: string; namespace?: string }[];
	roleRef?: { apiGroup?: string; kind: string; name: string };
	/** The roles a ClusterRole gathers its rules from. */
	aggregationRule?: { clusterRoleSelectors?: { matchLabels?: Record<string, string> }[] };
	[key: string]: unknown;
}

export interface PolicyRule {
	apiGroups?: string[];
	resources?: string[];
	resourceNames?: string[];
	nonResourceURLs?: string[];
	verbs?: string[];
}
