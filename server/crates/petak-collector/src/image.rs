//! The technology behind a container image, from an exact list. Anything else stays unknown.

use petak_core::types::Technology;

/// The last part of an image name, without its version.
const IMAGES: &[(&str, Technology)] = &[
    ("activemq", Technology::Activemq),
    ("activemq-artemis", Technology::Activemq),
    ("airflow", Technology::Airflow),
    ("alertmanager", Technology::Prometheus),
    ("argocd", Technology::ArgoCd),
    ("caddy", Technology::Caddy),
    ("cassandra", Technology::Cassandra),
    ("ceph", Technology::Ceph),
    ("cilium", Technology::Cilium),
    ("clickhouse", Technology::Clickhouse),
    ("clickhouse-server", Technology::Clickhouse),
    ("cockroach", Technology::Cockroachdb),
    ("couchbase", Technology::Couchbase),
    ("couchdb", Technology::Couchdb),
    ("elasticsearch", Technology::Elasticsearch),
    ("envoy", Technology::Envoy),
    ("fluentd", Technology::Fluentd),
    ("grafana", Technology::Grafana),
    ("haproxy", Technology::Haproxy),
    ("httpd", Technology::ApacheHttpd),
    ("influxdb", Technology::Influxdb),
    ("jaeger", Technology::Jaeger),
    ("jenkins", Technology::Jenkins),
    ("kafka", Technology::Kafka),
    ("keycloak", Technology::Keycloak),
    ("kibana", Technology::Kibana),
    ("kong", Technology::Kong),
    ("logstash", Technology::Logstash),
    ("loki", Technology::Loki),
    ("mariadb", Technology::Mariadb),
    ("meilisearch", Technology::Meilisearch),
    ("memcached", Technology::Memcached),
    ("milvus", Technology::Milvus),
    ("minio", Technology::Minio),
    ("mongo", Technology::Mongodb),
    ("mongodb", Technology::Mongodb),
    ("mysql", Technology::Mysql),
    ("nats", Technology::Nats),
    ("neo4j", Technology::Neo4j),
    ("nexus3", Technology::Nexus),
    ("nginx", Technology::Nginx),
    ("nginx-unprivileged", Technology::Nginx),
    ("opensearch", Technology::Opensearch),
    ("opentelemetry-collector", Technology::Opentelemetry),
    ("opentelemetry-collector-contrib", Technology::Opentelemetry),
    ("percona", Technology::Mysql),
    ("postgis", Technology::Postgresql),
    ("postgres", Technology::Postgresql),
    ("postgresql", Technology::Postgresql),
    ("prometheus", Technology::Prometheus),
    ("pulsar", Technology::Pulsar),
    ("qdrant", Technology::Qdrant),
    ("rabbitmq", Technology::Rabbitmq),
    ("redis", Technology::Redis),
    ("scylla", Technology::Scylladb),
    ("solr", Technology::Solr),
    ("sonarqube", Technology::Sonarqube),
    ("timescaledb", Technology::Timescaledb),
    ("tomcat", Technology::Tomcat),
    ("traefik", Technology::Traefik),
    ("valkey", Technology::Valkey),
    ("varnish", Technology::Varnish),
    ("vault", Technology::Vault),
];

/// `registry.example/library/postgres:18@sha256:…` is PostgreSQL.
pub fn technology(image: &str) -> Option<Technology> {
    let name = image.split('@').next()?.rsplit('/').next()?.split(':').next()?;
    IMAGES.iter().find(|(known, _)| *known == name).map(|(_, technology)| *technology)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_name_and_nothing_else() {
        assert_eq!(technology("postgres"), Some(Technology::Postgresql));
        assert_eq!(technology("postgres:18-alpine"), Some(Technology::Postgresql));
        assert_eq!(technology("registry.example:5000/library/redis:8@sha256:abc"), Some(Technology::Redis));
        assert_eq!(technology("registry.example/my-postgres-backup:1"), None);
        assert_eq!(technology("registry.example/postgres/exporter:1"), None);
        assert_eq!(technology(""), None);
    }
}
