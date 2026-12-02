import { Component, OnInit, inject, input, output, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import type { IconDefinition } from '@fortawesome/free-solid-svg-icons';
import { PreferencesService } from '../core/preferences.service';
import { iconSource } from '../core/icons';

interface FontAwesomeChoice {
  name: string;
  icon: IconDefinition;
}

@Component({
  imports: [TranslatePipe],
  selector: 'app-icon-picker',
  templateUrl: './icon-picker.html',
})
export class IconPickerComponent implements OnInit {
  private static readonly maxIconBytes = 512 * 1024;
  private readonly preferences = inject(PreferencesService);
  readonly iconBase64 = input<string | null>(null);
  readonly iconBase64Change = output<string | null>();
  protected readonly iconSearch = signal('');
  protected readonly fontAwesomeChoices = signal<FontAwesomeChoice[]>([]);
  protected readonly fontAwesomeLoading = signal(false);
  protected readonly errorMessage = signal('');

  ngOnInit(): void {
    this.loadFontAwesomeChoices();
  }

  protected onIconSearch(event: Event): void {
    this.iconSearch.set((event.currentTarget as HTMLInputElement).value);
  }

  protected filteredFontAwesomeChoices(): FontAwesomeChoice[] {
    const query = this.iconSearch().trim().toLowerCase();
    const choices = this.fontAwesomeChoices();
    const matches = query
      ? choices.filter((choice) => choice.name.toLowerCase().includes(query))
      : choices;
    return matches.slice(0, 60);
  }

  protected iconViewBox(icon: IconDefinition): string {
    return `0 0 ${icon.icon[0]} ${icon.icon[1]}`;
  }

  protected iconPaths(icon: IconDefinition): string[] {
    const paths = icon.icon[4];
    return Array.isArray(paths) ? paths : [paths];
  }

  protected iconSource(icon: string | null): string | null {
    return iconSource(icon);
  }

  protected async selectFontAwesomeIcon(icon: IconDefinition): Promise<void> {
    this.errorMessage.set('');
    try {
      const [width, height, , , paths] = icon.icon;
      const pathElements = (Array.isArray(paths) ? paths : [paths])
        .map((path) => `<path fill="#4d7050" d="${path}"/>`)
        .join('');
      const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="128" height="128" viewBox="0 0 ${width} ${height}">${pathElements}</svg>`;
      const image = new Image();
      const url = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' }));
      try {
        image.src = url;
        await image.decode();
        const canvas = document.createElement('canvas');
        canvas.width = 128;
        canvas.height = 128;
        const context = canvas.getContext('2d');
        if (!context) throw new Error('Canvas is unavailable.');
        const scale = Math.min(128 / width, 128 / height);
        const renderWidth = width * scale;
        const renderHeight = height * scale;
        context.drawImage(
          image,
          (128 - renderWidth) / 2,
          (128 - renderHeight) / 2,
          renderWidth,
          renderHeight,
        );
        this.iconBase64Change.emit(canvas.toDataURL('image/png').split(',')[1] ?? null);
      } finally {
        URL.revokeObjectURL(url);
      }
    } catch {
      this.errorMessage.set(
        this.preferences.translate('Could not create this icon. Please choose another one.'),
      );
    }
  }

  protected async onIconSelected(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    if (!file) return;

    this.errorMessage.set('');
    try {
      if (file.size > IconPickerComponent.maxIconBytes) {
        this.errorMessage.set(
          this.preferences.translate('Choose an image no larger than 512 KiB.'),
        );
        return;
      }

      const bytes = new Uint8Array(await file.arrayBuffer());
      if (!this.uploadImageMimeType(bytes)) {
        this.errorMessage.set(this.preferences.translate('Choose a PNG, JPEG, or ICO image.'));
        return;
      }

      let binary = '';
      for (let offset = 0; offset < bytes.length; offset += 0x8000) {
        binary += String.fromCharCode(...bytes.subarray(offset, offset + 0x8000));
      }
      this.iconBase64Change.emit(btoa(binary));
    } catch {
      this.errorMessage.set(
        this.preferences.translate('Could not read the selected image. Please try again.'),
      );
    } finally {
      input.value = '';
    }
  }

  protected removeIcon(): void {
    this.iconBase64Change.emit(null);
    this.errorMessage.set('');
  }

  private loadFontAwesomeChoices(): void {
    this.fontAwesomeLoading.set(true);
    import('@fortawesome/free-solid-svg-icons')
      .then(({ fas }) => {
        this.fontAwesomeChoices.set(
          Object.entries(fas)
            .map(([name, icon]) => ({ name, icon }))
            .sort((left, right) => left.name.localeCompare(right.name)),
        );
      })
      .catch(() => {
        this.errorMessage.set(
          this.preferences.translate('Could not load the Font Awesome icon library.'),
        );
      })
      .finally(() => this.fontAwesomeLoading.set(false));
  }

  private uploadImageMimeType(bytes: Uint8Array): string | null {
    if (
      bytes.length >= 8 &&
      bytes[0] === 0x89 &&
      bytes[1] === 0x50 &&
      bytes[2] === 0x4e &&
      bytes[3] === 0x47 &&
      bytes[4] === 0x0d &&
      bytes[5] === 0x0a &&
      bytes[6] === 0x1a &&
      bytes[7] === 0x0a
    ) {
      return 'image/png';
    }
    if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) {
      return 'image/jpeg';
    }
    if (bytes.length >= 6 && bytes[0] === 0 && bytes[1] === 0 && bytes[2] === 1 && bytes[3] === 0) {
      return 'image/x-icon';
    }
    return null;
  }
}
