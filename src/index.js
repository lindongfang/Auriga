/** @typedef {{ name: string, version: string }} ProjectMetadata */

/** @type {Readonly<ProjectMetadata>} */
export const projectMetadata = Object.freeze({
  name: 'auriga',
  version: '0.1.0'
});

/** @returns {Readonly<ProjectMetadata>} */
export function getProjectMetadata() {
  return projectMetadata;
}
