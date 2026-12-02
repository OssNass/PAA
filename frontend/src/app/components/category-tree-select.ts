import { Component, ElementRef, HostListener, inject, input, output, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { Category } from '../core/models';
import { iconSource } from '../core/icons';

interface CategoryOption {
  category: Category;
  depth: number;
}

@Component({
  imports: [TranslatePipe],
  selector: 'app-category-tree-select',
  templateUrl: './category-tree-select.html',
})
export class CategoryTreeSelectComponent {
  private readonly elementRef = inject(ElementRef<HTMLElement>);
  readonly categories = input<Category[]>([]);
  readonly value = input<string>('');
  readonly placeholder = input('Select a category');
  readonly ariaLabel = input('Category');
  readonly valueChange = output<string>();
  protected readonly expanded = signal(false);

  protected selectedCategory(): Category | undefined {
    return this.categories().find((category) => category.id === this.value());
  }

  protected treeOptions(): CategoryOption[] {
    const categories = this.categories();
    const children = new Map<string | null, Category[]>();
    for (const category of categories) {
      const siblings = children.get(category.parent_id) ?? [];
      siblings.push(category);
      children.set(category.parent_id, siblings);
    }
    for (const siblings of children.values()) {
      siblings.sort((left, right) => left.name.localeCompare(right.name));
    }

    const options: CategoryOption[] = [];
    const visited = new Set<string>();
    const append = (parentId: string | null, depth: number): void => {
      for (const category of children.get(parentId) ?? []) {
        if (visited.has(category.id)) continue;
        visited.add(category.id);
        options.push({ category, depth });
        append(category.id, depth + 1);
      }
    };
    append(null, 0);
    for (const category of categories) {
      if (!visited.has(category.id)) {
        visited.add(category.id);
        options.push({ category, depth: 0 });
        append(category.id, 1);
      }
    }
    return options;
  }

  protected categoryIconSource(icon: string | null): string | null {
    return iconSource(icon);
  }

  protected select(value: string): void {
    this.valueChange.emit(value);
    this.expanded.set(false);
  }

  protected toggle(): void {
    this.expanded.update((expanded) => !expanded);
  }

  protected close(): void {
    this.expanded.set(false);
  }

  @HostListener('document:click', ['$event'])
  protected closeOnOutsideClick(event: MouseEvent): void {
    if (!this.elementRef.nativeElement.contains(event.target as Node)) this.close();
  }
}
