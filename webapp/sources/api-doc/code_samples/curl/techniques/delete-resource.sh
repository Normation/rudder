curl --header "X-API-Token: yourToken" --request DELETE 'https://rudder.example.com/rudder/api/latest/techniques/plip/1.0/resources?resourceName=a/b/c/plop.txt'

# To delete a directory with all its content (files and sub-directories, recursively)
curl --header "X-API-Token: yourToken" --request DELETE 'https://rudder.example.com/rudder/api/latest/techniques/plip/1.0/resources?resourceName=a'
