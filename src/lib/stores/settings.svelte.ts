import { invoke } from "@tauri-apps/api/core";
import { toast } from "svelte-sonner";
import type { AppPreferences, ModelConfig, AgentConfig, ProxyConfig } from "../types";

export class SettingsStore {
  config = $state<AppPreferences>({ version: 1, models: [], agents: [], active_agent: "", proxy: { mode: "off" } });
  hasChanges = $state(false);
  isLoaded = $state(false);

  async load() {
    try {
      const rawConfig: any = await invoke("get_config");
      this.config = rawConfig as AppPreferences;
      // Ensure agents array exists if loading from old config
      if (!this.config.agents) {
        this.config.agents = [];
      }
      // Ensure active_agent exists
      if (!this.config.active_agent) {
        this.config.active_agent = "";
      }
      // Ensure proxy exists with default value
      if (this.config.proxy === undefined) {
        this.config.proxy = { mode: "off" };
      }
      this.config.agents = this.config.agents.map((agent) => ({
        ...agent,
        max_history_images: agent.max_history_images ?? null,
      }));
      // Ensure models have capabilities
      this.config.models = this.config.models.map(model => ({
        ...model,
        capabilities: {
          stream: model.capabilities?.stream ?? true,
          preserve_reasoning: model.capabilities?.preserve_reasoning ?? "Never",
          request_compression: model.capabilities?.request_compression ?? "off",
        },
        extra_body: model.extra_body ?? null,
        extra_headers: model.extra_headers ?? null,
      }));
      this.hasChanges = false;
      this.isLoaded = true;
    } catch (error) {
      console.error("Failed to load config:", error);
      toast.error("加载配置失败");
    }
  }

  async save() {
    try {
      await invoke("save_config", { config: this.config });
      toast.success("配置已保存");
      this.hasChanges = false;
      return true;
    } catch (error) {
      console.error("Failed to save config:", error);
      toast.error("保存失败");
      return false;
    }
  }

  async reset() {
    try {
      await invoke("reset_config");
      toast.success("所有设置已重置");
      this.hasChanges = false;
      await this.load();
      return true;
    } catch (error) {
      console.error("Failed to reset config:", error);
      toast.error("重置失败");
      return false;
    }
  }

  addModel(model: Omit<ModelConfig, "id">) {
    this.config.models.push({
      ...model,
      id: crypto.randomUUID(),
    });
    this.hasChanges = true;
  }

  updateModel(index: number, model: ModelConfig) {
    if (index >= 0 && index < this.config.models.length) {
      this.config.models[index] = { ...model };
      this.hasChanges = true;
    }
  }

  deleteModel(index: number) {
    if (index >= 0 && index < this.config.models.length) {
      this.config.models.splice(index, 1);
      this.hasChanges = true;
    }
  }

  addAgent(agent: Omit<AgentConfig, "id">) {
    this.config.agents.push({
      ...agent,
      id: crypto.randomUUID(),
    });
    this.hasChanges = true;
  }

  updateAgent(index: number, agent: AgentConfig) {
    if (index >= 0 && index < this.config.agents.length) {
      this.config.agents[index] = { ...agent };
      this.hasChanges = true;
    }
  }

  deleteAgent(index: number) {
    if (index >= 0 && index < this.config.agents.length) {
      this.config.agents.splice(index, 1);
      this.hasChanges = true;
    }
  }

  setActiveAgent(agentId: string) {
    this.config.active_agent = agentId;
    this.hasChanges = true;
  }

  setProxyConfig(proxyConfig: ProxyConfig | null) {
    this.config.proxy = proxyConfig;
    this.hasChanges = true;
  }

  // For backward compatibility
  setProxy(proxy: string | null) {
    this.config.proxy = proxy ? { mode: "manual", address: proxy } : { mode: "off" };
    this.hasChanges = true;
  }

  copyModel(index: number) {
    if (index >= 0 && index < this.config.models.length) {
      const originalModel = this.config.models[index];
      const copiedModel: ModelConfig = {
        ...originalModel,
        id: crypto.randomUUID(),
        name: `${originalModel.name} (copy)`,
      };
      this.config.models.splice(index + 1, 0, copiedModel);
      this.hasChanges = true;
    }
  }

  moveUp(index: number) {
    if (index > 0) {
      [this.config.models[index], this.config.models[index - 1]] = [
        this.config.models[index - 1],
        this.config.models[index],
      ];
      this.hasChanges = true;
    }
  }

  moveDown(index: number) {
    if (index < this.config.models.length - 1) {
      [this.config.models[index], this.config.models[index + 1]] = [
        this.config.models[index + 1],
        this.config.models[index],
      ];
      this.hasChanges = true;
    }
  }
}

export const settingsStore = new SettingsStore();
