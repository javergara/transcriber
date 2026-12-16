import { type App, Modal, Setting } from "obsidian";
import { tr } from "./i18n.ts";

/** Asks something with a few answers; closing it is `null`. */
export function askUser<T extends string>(
  app: App,
  title: string,
  text: string[],
  answers: { id: T; label: string; main?: boolean }[],
): Promise<T | null> {
  return new Promise((done) => {
    let answer: T | null = null;
    const modal = new Modal(app);
    modal.setTitle(title);
    for (const line of text) modal.contentEl.createEl("p", { text: line });
    const buttons = new Setting(modal.contentEl);
    buttons.addButton((b) => b.setButtonText(tr("Cancelar", "Cancel")).onClick(() => modal.close()));
    for (const a of answers) {
      buttons.addButton((b) => {
        b.setButtonText(a.label).onClick(() => {
          answer = a.id;
          modal.close();
        });
        if (a.main) b.setCta();
      });
    }
    modal.onClose = () => done(answer);
    modal.open();
  });
}
