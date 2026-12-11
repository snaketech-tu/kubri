// Mirrors the serialized types of the kubri-core crate. Types in ./generated are written from
// the Rust types by `cargo test` (ts-rs); move a type there instead of copying it here.

import type { Call } from './rpc';
import type { RemoteApi } from './remote';
import type { AccessCheck } from './generated/AccessCheck';
import type { AgentCall } from './generated/AgentCall';
import type { AgentConnection } from './generated/AgentConnection';
import type { AgentRequest } from './generated/AgentRequest';
import type { AgentSettings } from './generated/AgentSettings';
import type { Attention } from './generated/Attention';
import type { AttentionObject } from './generated/AttentionObject';
import type { Alias } from './generated/Alias';
import type { Amounts } from './generated/Amounts';
import type { ApplyItem } from './generated/ApplyItem';
import type { ApplyOutcome } from './generated/ApplyOutcome';
import type { ApplyRequest } from './generated/ApplyRequest';
import type { BenchInfo } from './generated/BenchInfo';
import type { BenchRequest } from './generated/BenchRequest';
import type { BenchResults } from './generated/BenchResults';
import type { BenchState } from './generated/BenchState';
import type { Capacity } from './generated/Capacity';
import type { Cell } from './generated/Cell';
import type { CertificateAlert } from './generated/CertificateAlert';
import type { Change } from './generated/Change';
import type { Channel } from './generated/Channel';
import type { ChangeKind } from './generated/ChangeKind';
import type { Chart } from './generated/Chart';
import type { ChartRange } from './generated/ChartRange';
import type { ChartSeries } from './generated/ChartSeries';
import type { ChartUnit } from './generated/ChartUnit';
import type { Charts } from './generated/Charts';
import type { ClusterInfo } from './generated/ClusterInfo';
import type { Column } from './generated/Column';
import type { ColumnSettings } from './generated/ColumnSettings';
import type { ConfigFile } from './generated/ConfigFile';
import type { ConnectionSettings } from './generated/ConnectionSettings';
import type { ContainerImage } from './generated/ContainerImage';
import type { ContainerResources } from './generated/ContainerResources';
import type { ContextInfo } from './generated/ContextInfo';
import type { ContextList } from './generated/ContextList';
import type { ContextSettings } from './generated/ContextSettings';
import type { Consumer } from './generated/Consumer';
import type { Consumers } from './generated/Consumers';
import type { CustomColumn } from './generated/CustomColumn';
import type { DashboardLink } from './generated/DashboardLink';
import type { Dashboards } from './generated/Dashboards';
import type { DebugRequest } from './generated/DebugRequest';
import type { DebugSession } from './generated/DebugSession';
import type { DebugSettings } from './generated/DebugSettings';
import type { DeleteOptions } from './generated/DeleteOptions';
import type { DiffSettings } from './generated/DiffSettings';
import type { DrainOptions } from './generated/DrainOptions';
import type { DrainReport } from './generated/DrainReport';
import type { Drill } from './generated/Drill';
import type { Endpoint } from './generated/Endpoint';
import type { EventInfo } from './generated/EventInfo';
import type { ExplainAnswer } from './generated/ExplainAnswer';
import type { ExplainCli } from './generated/ExplainCli';
import type { ExplainClis } from './generated/ExplainClis';
import type { ExplainPrompt } from './generated/ExplainPrompt';
import type { ExplainProvider } from './generated/ExplainProvider';
import type { ExplainSettings } from './generated/ExplainSettings';
import type { ExplainSubject } from './generated/ExplainSubject';
import type { FavoriteCopy } from './generated/FavoriteCopy';
import type { FavoriteForward } from './generated/FavoriteForward';
import type { FavoriteStart } from './generated/FavoriteStart';
import type { FieldTest } from './generated/FieldTest';
import type { Finding } from './generated/Finding';
import type { FleetCluster } from './generated/FleetCluster';
import type { FleetProblem } from './generated/FleetProblem';
import type { GitOpsAction } from './generated/GitOpsAction';
import type { Grant } from './generated/Grant';
import type { Graph } from './generated/Graph';
import type { GraphEdge } from './generated/GraphEdge';
import type { GraphNode } from './generated/GraphNode';
import type { Guard } from './generated/Guard';
import type { Health } from './generated/Health';
import type { HelmChange } from './generated/HelmChange';
import type { HelmChartRef } from './generated/HelmChartRef';
import type { HelmOutcome } from './generated/HelmOutcome';
import type { HelmRelease } from './generated/HelmRelease';
import type { HelmReleaseDetails } from './generated/HelmReleaseDetails';
import type { HistoryDetail } from './generated/HistoryDetail';
import type { HistoryEntry } from './generated/HistoryEntry';
import type { HistoryPage } from './generated/HistoryPage';
import type { HistoryQuery } from './generated/HistoryQuery';
import type { HistorySettings } from './generated/HistorySettings';
import type { Hotkey } from './generated/Hotkey';
import type { HubChart } from './generated/HubChart';
import type { Identity } from './generated/Identity';
import type { Integration } from './generated/Integration';
import type { IntegrationSettings } from './generated/IntegrationSettings';
import type { Integrations } from './generated/Integrations';
import type { Issue } from './generated/Issue';
import type { Jump } from './generated/Jump';
import type { K9sConfig } from './generated/K9sConfig';
import type { KindPulse } from './generated/KindPulse';
import type { KindView } from './generated/KindView';
import type { KubeconfigFile } from './generated/KubeconfigFile';
import type { LabelTemplate } from './generated/LabelTemplate';
import type { LatestRelease } from './generated/LatestRelease';
import type { Level } from './generated/Level';
import type { Limits } from './generated/Limits';
import type { LocalClusterTool } from './generated/LocalClusterTool';
import type { LocalClusters } from './generated/LocalClusters';
import type { LocalTerminalInfo } from './generated/LocalTerminalInfo';
import type { LocalTerminalOptions } from './generated/LocalTerminalOptions';
import type { LogEvent } from './generated/LogEvent';
import type { LogLevel } from './generated/LogLevel';
import type { LogLine } from './generated/LogLine';
import type { LogOptions } from './generated/LogOptions';
import type { LogSource } from './generated/LogSource';
import type { LoggerSettings } from './generated/LoggerSettings';
import type { LokiLogs } from './generated/LokiLogs';
import type { LokiRequest } from './generated/LokiRequest';
import type { Manager } from './generated/Manager';
import type { MemoryFix } from './generated/MemoryFix';
import type { MetricsKind } from './generated/MetricsKind';
import type { NewContext } from './generated/NewContext';
import type { NodeFit } from './generated/NodeFit';
import type { NodeRoom } from './generated/NodeRoom';
import type { ObjectRef } from './generated/ObjectRef';
import type { Owner } from './generated/Owner';
import type { PathStep } from './generated/PathStep';
import type { Permissions } from './generated/Permissions';
import type { Plugin } from './generated/Plugin';
import type { PluginInput } from './generated/PluginInput';
import type { PluginRun } from './generated/PluginRun';
import type { PodIssue } from './generated/PodIssue';
import type { PortForwardInfo } from './generated/PortForwardInfo';
import type { PortForwardRequest } from './generated/PortForwardRequest';
import type { Preview } from './generated/Preview';
import type { Pulse } from './generated/Pulse';
import type { QuotaRoom } from './generated/QuotaRoom';
import type { Rbac } from './generated/Rbac';
import type { RecentEvent } from './generated/RecentEvent';
import type { RecorderStatus } from './generated/RecorderStatus';
import type { Reference } from './generated/Reference';
import type { ReleaseChanges } from './generated/ReleaseChanges';
import type { RenderedView } from './generated/RenderedView';
import type { RequestPath } from './generated/RequestPath';
import type { ResourceInfo } from './generated/ResourceInfo';
import type { ResourceRef } from './generated/ResourceRef';
import type { Rollout } from './generated/Rollout';
import type { RightSizing } from './generated/RightSizing';
import type { RoleState } from './generated/RoleState';
import type { Row } from './generated/Row';
import type { Rule } from './generated/Rule';
import type { SanitizerReport } from './generated/SanitizerReport';
import type { SanitizerSection } from './generated/SanitizerSection';
import type { SavedSearch } from './generated/SavedSearch';
import type { SearchHit } from './generated/SearchHit';
import type { SearchRequest } from './generated/SearchRequest';
import type { SearchResult } from './generated/SearchResult';
import type { ServiceCheck } from './generated/ServiceCheck';
import type { Settings } from './generated/Settings';
import type { SettingsReply } from './generated/SettingsReply';
import type { SizeAdvice } from './generated/SizeAdvice';
import type { SizeReason } from './generated/SizeReason';
import type { SnapshotInfo } from './generated/SnapshotInfo';
import type { Span } from './generated/Span';
import type { SubjectInfo } from './generated/SubjectInfo';
import type { TableEvent } from './generated/TableEvent';
import type { TableScope } from './generated/TableScope';
import type { TerminalMode } from './generated/TerminalMode';
import type { TerminalOptions } from './generated/TerminalOptions';
import type { TerminalSettings } from './generated/TerminalSettings';
import type { Threshold } from './generated/Threshold';
import type { Usage } from './generated/Usage';
import type { Utilization } from './generated/Utilization';
import type { ViewSet } from './generated/ViewSet';
import type { WaitingPod } from './generated/WaitingPod';
import type { XrayNode } from './generated/XrayNode';

export type {
	AccessCheck,
	AgentCall,
	AgentConnection,
	AgentRequest,
	AgentSettings,
	Attention,
	AttentionObject,
	Alias,
	Amounts,
	ApplyItem,
	ApplyOutcome,
	ApplyRequest,
	BenchInfo,
	BenchRequest,
	BenchResults,
	BenchState,
	Capacity,
	Cell,
	CertificateAlert,
	Change,
	Channel,
	ChangeKind,
	Chart,
	ChartRange,
	ChartSeries,
	ChartUnit,
	Charts,
	ClusterInfo,
	Column,
	ColumnSettings,
	ConfigFile,
	ConnectionSettings,
	ContainerImage,
	ContainerResources,
	ContextInfo,
	ContextList,
	ContextSettings,
	Consumer,
	Consumers,
	CustomColumn,
	DashboardLink,
	Dashboards,
	DebugRequest,
	DebugSession,
	DebugSettings,
	DeleteOptions,
	DiffSettings,
	DrainOptions,
	DrainReport,
	Drill,
	Endpoint,
	EventInfo,
	ExplainAnswer,
	ExplainCli,
	ExplainClis,
	ExplainPrompt,
	ExplainProvider,
	ExplainSettings,
	ExplainSubject,
	FavoriteCopy,
	FavoriteForward,
	FavoriteStart,
	FieldTest,
	Finding,
	FleetCluster,
	FleetProblem,
	GitOpsAction,
	Grant,
	Graph,
	GraphEdge,
	GraphNode,
	Guard,
	Health,
	HelmChange,
	HelmChartRef,
	HelmOutcome,
	HelmRelease,
	HelmReleaseDetails,
	HistoryDetail,
	HistoryEntry,
	HistoryPage,
	HistoryQuery,
	HistorySettings,
	Hotkey,
	HubChart,
	Identity,
	Integration,
	IntegrationSettings,
	Integrations,
	Issue,
	Jump,
	K9sConfig,
	KindPulse,
	KindView,
	KubeconfigFile,
	LabelTemplate,
	LatestRelease,
	Level,
	Limits,
	LocalClusterTool,
	LocalClusters,
	LocalTerminalInfo,
	LocalTerminalOptions,
	LogEvent,
	LogLevel,
	LogLine,
	LogOptions,
	LogSource,
	LoggerSettings,
	LokiLogs,
	LokiRequest,
	Manager,
	MemoryFix,
	MetricsKind,
	NewContext,
	NodeFit,
	NodeRoom,
	ObjectRef,
	Owner,
	PathStep,
	Permissions,
	Plugin,
	PluginInput,
	PluginRun,
	PodIssue,
	PortForwardInfo,
	PortForwardRequest,
	Preview,
	Pulse,
	QuotaRoom,
	Rbac,
	RecentEvent,
	RecorderStatus,
	Reference,
	ReleaseChanges,
	RenderedView,
	RequestPath,
	ResourceInfo,
	ResourceRef,
	Rollout,
	RightSizing,
	RoleState,
	Row,
	Rule,
	SanitizerReport,
	SanitizerSection,
	SavedSearch,
	SearchHit,
	SearchRequest,
	SearchResult,
	ServiceCheck,
	Settings,
	SettingsReply,
	SizeAdvice,
	SizeReason,
	SnapshotInfo,
	Span,
	SubjectInfo,
	TableEvent,
	TableScope,
	TerminalMode,
	TerminalOptions,
	TerminalSettings,
	Threshold,
	Usage,
	Utilization,
	ViewSet,
	WaitingPod,
	XrayNode
};

export type IntegrationId = Integration['id'];

export interface KubeObject {
	apiVersion?: string;
	kind?: string;
	metadata: {
		name: string;
		namespace?: string;
		uid?: string;
		resourceVersion?: string;
		creationTimestamp?: string;
		deletionTimestamp?: string;
		labels?: Record<string, string>;
		annotations?: Record<string, string>;
		ownerReferences?: { apiVersion?: string; kind: string; name: string; uid?: string; controller?: boolean }[];
		managedFields?: unknown[];
		[key: string]: unknown;
	};
	spec?: Record<string, any>;
	status?: Record<string, any>;
	[key: string]: unknown;
}

export type TerminalEvent =
	| { type: 'ready'; container: string }
	| { type: 'data'; data: Uint8Array }
	| { type: 'exit'; message: string | null };

export interface TerminalSession {
	write(data: string): void;
	resize(cols: number, rows: number): void;
	close(): void;
}

/** The latest release, and whether the desktop app can install it itself. */
export interface UpdateCheck extends LatestRelease {
	/** Kubri downloads, checks and installs it, then starts again. Only in the desktop app. */
	installable?: boolean;
	/** Why it cannot, when the release is newer: the download page is the way then. */
	manual?: string | null;
}

/** Files dragged onto the desktop app's window: over it, gone again, or dropped with their paths. */
export type FileDrop = { type: 'over' } | { type: 'leave' } | { type: 'drop'; paths: string[] };

/** How far installing an update has come. */
export type UpdateProgress = { type: 'download'; done: number; total: number | null } | { type: 'install' };

export interface Backend {
	/** Runs a call of the core's call table (`crates/kubri-core/src/call.rs`) by its name. */
	call: Call;
	/** Asks for kubeconfig files in the system's file dialog; null where there is none (the browser). */
	chooseKubeconfigFiles(): Promise<string[] | null>;
	/** Reads these kubeconfig files where they are from now on. Desktop only. */
	addKubeconfigFiles(paths: string[]): Promise<ContextList>;
	/** Stops reading a file chosen in Kubri. Desktop only. */
	removeKubeconfigFile(path: string): Promise<ContextList>;
	/** Follows files dragged onto the window, with their paths; resolves to a function that stops. Desktop only. */
	onFileDrop?(on: (event: FileDrop) => void): Promise<() => void>;
	/** Saves a namespace, or the whole cluster for null, to a snapshot file. Returns where the
	 * desktop app saved it; the browser downloads it and returns null. */
	takeSnapshot(namespace: string | null): Promise<string | null>;
	/** Opens a snapshot file in place of a cluster, read-only. */
	openSnapshot(file: File): Promise<ClusterInfo>;
	agentConnection(): Promise<AgentConnection>;
	/** Makes a new token; agents with the old one are refused. */
	newAgentToken(): Promise<AgentConnection>;
	/** Changes agents wait to have allowed; asking marks the window as open. */
	agentRequests(): Promise<AgentRequest[]>;
	answerAgent(id: number, allow: boolean): Promise<boolean>;
	agentCalls(): Promise<AgentCall[]>;
	/** Whether an API key of the provider is stored; the key itself never comes back. */
	explainKey(provider: ExplainProvider): Promise<{ hasKey: boolean }>;
	/** Stores the provider's key, or removes it with null. Each provider keeps its own. */
	setExplainKey(provider: ExplainProvider, key: string | null): Promise<{ hasKey: boolean }>;
	/** Gathers what Explain would send; nothing leaves Kubri yet. */
	explainPrompt(subject: ExplainSubject): Promise<ExplainPrompt>;
	/** Sends the prompt's text to the model in the settings. */
	explain(text: string): Promise<ExplainAnswer>;
	/** Starts a live table and returns a function that stops it. */
	watchTable(
		resource: ResourceRef,
		namespace: string | null,
		scope: TableScope | null,
		onEvent: (event: TableEvent) => void
	): () => void;
	/** Streams logs of a pod, workload or Service and returns a function that stops it. */
	streamLogs(target: ObjectRef, options: LogOptions, onEvent: (event: LogEvent) => void): () => void;
	/** Opens a shell or attaches to a container. */
	openTerminal(target: ObjectRef, options: TerminalOptions, onEvent: (event: TerminalEvent) => void): TerminalSession;
	/** The latest release on `channel`, and in the desktop app whether it can install it. */
	checkUpdate(channel: Channel): Promise<UpdateCheck>;
	/** Installs the update `checkUpdate` found and starts Kubri again. Only in the desktop app. */
	installUpdate(onProgress: (progress: UpdateProgress) => void): Promise<void>;
	/** Runs a plugin in a terminal. */
	openPlugin(run: PluginRun, onEvent: (event: TerminalEvent) => void): TerminalSession;
	/** Makes a cluster on this computer, showing the tool's progress like a terminal. */
	createLocalCluster(
		request: { tool: LocalClusterTool; cols: number; rows: number },
		onEvent: (event: TerminalEvent) => void
	): TerminalSession;
	/** Opens a shell on this computer, or on the server in the web app. */
	openLocalTerminal(options: LocalTerminalOptions, onEvent: (event: TerminalEvent) => void): TerminalSession;
	/** The desktop app, where port-forwards and plugins run on this computer. */
	desktop: boolean;
	/** Opens a web address in a new tab, or in the default browser from the desktop app. */
	openUrl(url: string): Promise<void>;
	/** Saves text as a file. Returns the path when the desktop app saved it to Downloads. */
	saveText(name: string, text: string): Promise<string | null>;
	/** Remote access from the user's other devices, such as a phone. Only in the desktop app. */
	remote?: RemoteApi;
}

