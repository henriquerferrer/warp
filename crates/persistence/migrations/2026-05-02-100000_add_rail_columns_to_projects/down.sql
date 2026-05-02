DROP INDEX IF EXISTS projects_rail_position_idx;
ALTER TABLE projects DROP COLUMN rail_position;
ALTER TABLE projects DROP COLUMN glyph;
ALTER TABLE projects DROP COLUMN color;
ALTER TABLE projects DROP COLUMN name;
