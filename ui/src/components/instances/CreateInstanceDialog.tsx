import { useState } from "react";
import yaml from "js-yaml";
import FormField from "@/components/create/FormField";

interface CreateInstanceDialogProps {
  /** Creates the instance from its graph definition. */
  onSave: (definition: Record<string, unknown>) => Promise<void>;
  onCancel: () => void;
  /** Pre-fill the instance ID field (e.g. from a URL param that wasn't found) */
  initialId?: string;
}

/**
 * Creates an instance: an empty graph definition with its ID, or a
 * definition file whose `instance.id` becomes the ID given here.
 */
export default function CreateInstanceDialog({
  onSave,
  onCancel,
  initialId,
}: CreateInstanceDialogProps) {
  const [id, setId] = useState(initialId ?? "");
  const [definition, setDefinition] = useState<{ file: string; value: Record<string, unknown> } | null>(null);
  const [error, setError] = useState("");
  const [fileError, setFileError] = useState("");
  const [saving, setSaving] = useState(false);

  const readFile = async (file: File) => {
    try {
      const value = yaml.load(await file.text());
      if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error("A definition is a map.");
      setDefinition({ file: file.name, value: value as Record<string, unknown> });
      setFileError("");
    } catch (failure) {
      setDefinition(null);
      setFileError(failure instanceof Error ? failure.message : String(failure));
    }
  };

  const handleSave = async () => {
    if (!id.trim()) {
      setError("Required");
      return;
    }
    const base = definition?.value ?? { version: 1 };
    const instance = (base.instance ?? {}) as Record<string, unknown>;
    setSaving(true);
    try {
      await onSave({ ...base, instance: { ...instance, id: id.trim() } });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : "Failed to create instance");
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-sm animate-fade-in">
      <div className="bg-drasi-surface border border-drasi-border rounded-2xl p-6 max-w-md w-full mx-4 shadow-2xl">
        <h2 className="text-lg font-bold text-drasi-text-primary mb-4">
          Create Instance
        </h2>
        <div className="space-y-4">
          <FormField
            label="Instance ID"
            field="id"
            value={id}
            onChange={(_, v) => {
              setId(String(v));
              setError("");
            }}
            error={error}
            required
            placeholder="my-instance"
          />
          <div className="space-y-1">
            <label className="text-xs font-medium text-drasi-text-secondary uppercase tracking-wider" htmlFor="create-instance-definition">
              Graph definition (optional)
            </label>
            <input
              id="create-instance-definition"
              type="file"
              accept=".yaml,.yml,.json"
              onChange={(event) => {
                const file = event.target.files?.[0];
                if (file) void readFile(file);
              }}
              className="block w-full text-xs text-drasi-text-secondary"
            />
            {fileError ? (
              <p className="text-[10px] text-drasi-error">{fileError}</p>
            ) : (
              <p className="text-[10px] text-drasi-text-secondary">
                {definition
                  ? `The instance starts with the components of ${definition.file}.`
                  : "Without a file the instance starts empty; add components or apply a definition later."}
              </p>
            )}
          </div>
        </div>

        <div className="flex justify-end gap-2 mt-6">
          <button onClick={onCancel} className="action-btn-ghost" disabled={saving}>
            Cancel
          </button>
          <button onClick={handleSave} className="action-btn-primary" disabled={saving}>
            {saving ? "Creating…" : "Create"}
          </button>
        </div>
      </div>
    </div>
  );
}
