export type PluginStatus = 'not_installed' | 'installing' | 'ready' | 'failed';

/** One entry of `GET /api/v1/plugins`. `version` is set only when ready, `error` only when failed. */
export type Plugin = {
	id: string;
	name: string;
	description: string;
	enabled: boolean;
	status: PluginStatus;
	version: string | null;
	error: string | null;
};
