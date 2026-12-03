-- Where each server is reached, as its agent last said (decision 0050): where DNS points its apps' names.
ALTER TABLE servers ADD COLUMN address text;
