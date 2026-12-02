export function iconSource(icon: string | null): string | null {
  if (!icon) return null;
  const mimeType = icon.startsWith('iVBORw0KGgo')
    ? 'image/png'
    : icon.startsWith('/9j/')
      ? 'image/jpeg'
      : icon.startsWith('R0lGOD')
        ? 'image/gif'
        : icon.startsWith('UklGR')
          ? 'image/webp'
          : icon.startsWith('AAAB')
            ? 'image/x-icon'
            : null;
  return mimeType ? `data:${mimeType};base64,${icon}` : null;
}
