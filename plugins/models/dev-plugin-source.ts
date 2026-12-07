// This opt-in selects a channel at dev startup. The key must never come from the network feed.
export const githubPluginSource = import.meta.env.VITE_MSA_PLUGIN_SOURCE === 'github'
export const githubCatalogKey: unknown = import.meta.env.VITE_MSA_PLUGIN_PUBLIC_KEY
